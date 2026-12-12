use super::*;
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Case {
    New,
    Hidden,
    Visible,
    OtherScene,
    Web,
    OtherWindow,
    ExistingManual,
    WrongMatch,
    Unavailable,
    Switched,
    Dropped,
    Closed,
    Duplicate,
    Large,
    Refused,
}

async fn run(case: Case, writes: &[&str]) -> Result<OverlaySourceOutcome, ObsError> {
    let window = OverlayWindow::for_class("Demo#1:main").unwrap();
    assert!(
        window
            .0
            .starts_with("DanmakuVoice · Overlay:Demo#221#3Amain:")
    );
    let target = window.clone();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let endpoint = ObsSettings {
        port: listener.local_addr().unwrap().port(),
        ..Default::default()
    };
    let task = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        socket
            .send(Message::text(r#"{"op":0,"d":{"rpcVersion":1}}"#))
            .await
            .unwrap();
        let hello: Value =
            serde_json::from_str(socket.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
        assert_eq!(hello["op"], 1);
        socket
            .send(Message::text(r#"{"op":2,"d":{}}"#))
            .await
            .unwrap();
        let mut input = matches!(
            case,
            Case::Hidden
                | Case::Visible
                | Case::OtherScene
                | Case::OtherWindow
                | Case::WrongMatch
                | Case::ExistingManual
                | Case::Duplicate
        );
        let mut here = input && case != Case::OtherScene;
        let mut enabled = here && case != Case::Hidden;
        let mut changes = Vec::new();
        let mut scenes = 0;
        while let Some(Ok(Message::Text(text))) = socket.next().await {
            let v: Value = serde_json::from_str(&text).unwrap();
            let d = &v["d"];
            let args = &d["requestData"];
            let op = d["requestType"].as_str().unwrap();
            let mut code = 100;
            let response = match op {
                "GetVersion" => json!({"obsVersion":"33","obsWebSocketVersion":"5"}),
                "GetStreamStatus" => json!({"outputActive":true}),
                "GetVideoSettings" => {
                    if case == Case::Large {
                        json!({"baseWidth":7680,"baseHeight":4320})
                    } else {
                        json!({"baseWidth":1280,"baseHeight":720})
                    }
                }
                "GetCurrentProgramScene" => {
                    scenes += 1;
                    json!({"currentProgramSceneName":if case==Case::Switched&&scenes>1{"elsewhere"}else{"演示"}})
                }
                "GetSceneItemList" => {
                    assert_eq!(args["sceneName"], "演示");
                    let mut items = vec![
                        json!({"sourceName":OVERLAY_SOURCE_NAME,"inputKind":"browser_source","sceneItemEnabled":case==Case::Web,"sceneItemId":3}),
                    ];
                    if here {
                        items.push(json!({"sourceName":if case==Case::ExistingManual{"My capture"}else{NATIVE_OVERLAY_TITLE},
                            "inputKind":KIND,"sceneItemEnabled":enabled,"sceneItemId":77}));
                        if case == Case::Duplicate {
                            items.push(items[1].clone());
                        }
                    }
                    json!({"sceneItems":items})
                }
                "GetInputSettings" => {
                    if case != Case::ExistingManual {
                        assert_eq!(args["inputName"], NATIVE_OVERLAY_TITLE);
                    }
                    if input {
                        let mut settings = target.settings();
                        if case == Case::OtherWindow {
                            settings["window"] = json!("a different window");
                        }
                        if case == Case::WrongMatch {
                            settings["priority"] = json!(0);
                        }
                        json!({"inputKind":KIND,"inputSettings":settings})
                    } else {
                        code = 600;
                        Value::Null
                    }
                }
                "GetInputPropertiesListPropertyItems" => {
                    assert_eq!(
                        args,
                        &json!({"inputName":NATIVE_OVERLAY_TITLE,"propertyName":"method"})
                    );
                    json!({"propertyItems":[{"itemValue":1,"itemEnabled":true},{"itemValue":2,"itemEnabled":case!=Case::Unavailable}]})
                }
                "CreateSceneItem" | "CreateInput" => {
                    assert_eq!(args["sceneName"], "演示");
                    assert_eq!(args["sceneItemEnabled"], false);
                    assert!(!here);
                    if op == "CreateInput" {
                        assert!(!input);
                        assert_eq!(args["inputName"], NATIVE_OVERLAY_TITLE);
                        assert_eq!(args["inputKind"], "window_capture");
                        assert_eq!(
                            args["inputSettings"],
                            json!({"window":target.0,"method":2,"priority":1,"cursor":false,"capture_audio":false,"client_area":true})
                        );
                        input = true;
                    } else {
                        assert!(input);
                        assert_eq!(args["sourceName"], NATIVE_OVERLAY_TITLE);
                    }
                    here = true;
                    changes.push(op.to_owned());
                    json!({"sceneItemId":77})
                }
                "SetSceneItemTransform" => {
                    assert!(!enabled);
                    assert_eq!(
                        args,
                        &json!({"sceneName":"演示","sceneItemId":77,"sceneItemTransform":{"scaleX":1.875,"scaleY":1.875}})
                    );
                    changes.push(op.to_owned());
                    Value::Null
                }
                "SetSceneItemEnabled" => {
                    assert!(here && !enabled);
                    assert_eq!(
                        args,
                        &json!({"sceneName":"演示","sceneItemId":77,"sceneItemEnabled":true})
                    );
                    changes.push(op.to_owned());
                    enabled = case != Case::Dropped;
                    if case == Case::Refused {
                        code = 601;
                    }
                    Value::Null
                }
                _ => panic!("unexpected OBS operation {op}"),
            };
            socket.send(Message::text(json!({"op":7,"d":{"requestType":op,"requestId":d["requestId"],"requestStatus":{"result":code==100,"code":code},"responseData":response}}).to_string())).await.unwrap();
        }
        changes
    });
    let result = add_window_source(&endpoint, None, &window, || case != Case::Closed)
        .await
        .unwrap();
    assert_eq!(task.await.unwrap(), writes);
    assert!(result.probe.streaming);
    result.overlay
}

#[tokio::test]
async fn install_and_reuse_without_replacing_captures_or_transforms() {
    let outcome = run(Case::New, &["CreateInput", "SetSceneItemEnabled"])
        .await
        .unwrap();
    assert_eq!(outcome.scene, "演示");
    assert_eq!((outcome.width, outcome.height), (1280, 720));
    assert!(outcome.created && outcome.added_to_scene);
    let result = run(Case::Visible, &[]).await.unwrap();
    assert!(!result.created && !result.updated && !result.added_to_scene);
    assert!(
        run(Case::Hidden, &["SetSceneItemEnabled"])
            .await
            .unwrap()
            .updated
    );
    assert!(
        !run(
            Case::OtherScene,
            &["CreateSceneItem", "SetSceneItemEnabled"]
        )
        .await
        .unwrap()
        .created
    );
    assert!(
        run(
            Case::Large,
            &[
                "CreateInput",
                "SetSceneItemTransform",
                "SetSceneItemEnabled"
            ]
        )
        .await
        .unwrap()
        .created
    );
}

#[tokio::test]
async fn visible_web_source_or_conflicting_user_items_are_left_untouched() {
    assert!(matches!(
        run(Case::Web, &[]).await,
        Err(ObsError::BrowserVisible)
    ));
    for case in [
        Case::OtherWindow,
        Case::ExistingManual,
        Case::WrongMatch,
        Case::Duplicate,
    ] {
        assert!(matches!(
            run(case, &[]).await,
            Err(ObsError::CaptureConflict)
        ));
    }
}

#[tokio::test]
async fn no_success_for_disabled_wgc_changed_scenes_closed_surfaces_or_missing_confirmation() {
    assert!(matches!(
        run(Case::Closed, &[]).await,
        Err(ObsError::CaptureClosed)
    ));
    assert!(matches!(
        run(Case::Switched, &[]).await,
        Err(ObsError::SceneChanged)
    ));
    assert!(matches!(
        run(Case::Unavailable, &["CreateInput"]).await,
        Err(ObsError::CaptureUnsupported)
    ));
    let writes = &["CreateInput", "SetSceneItemEnabled"];
    assert!(matches!(
        run(Case::Dropped, writes).await,
        Err(ObsError::CaptureUnconfirmed)
    ));
    assert!(matches!(
        run(Case::Refused, writes).await,
        Err(ObsError::Request { code: 601, .. })
    ));
}

#[tokio::test]
async fn remote_is_rejected_before_opening_a_connection() {
    let settings = ObsSettings {
        host: "obs.example.invalid".into(),
        ..Default::default()
    };
    let window = OverlayWindow::for_class("Winit").unwrap();
    assert!(matches!(
        add_window_source(&settings, None, &window, || true).await,
        Err(ObsError::OverlayRemote)
    ));
    assert!(OverlayWindow::for_class("").is_none());
    assert!(OverlayWindow::for_class("line\nbreak").is_none());
}
