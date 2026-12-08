"""Review two *application-only*, same-size PNGs; never captures a screen.
No alignment, resampling, screenshot editing or automatic acceptance of a new golden.
Use --max-mae for a previously accepted, hardware/DPI-matched regression gate.
"""
import argparse, json, math
from pathlib import Path
from PIL import Image, ImageChops, ImageStat

def compare(a_path, b_path, out, deep=False, max_mae=None, dpr=1):
    with Image.open(a_path) as im: a=im.convert("RGB")
    with Image.open(b_path) as im: b=im.convert("RGB")
    if a.size!=b.size:
        raise ValueError(f"Geometry mismatch (reference {a.size}, candidate {b.size}); no resizing allowed")
    w,h=a.size; horizon=round(h*(96 if deep else 476)/740)
    diff=ImageChops.difference(a,b)
    def score(box):
        cut=diff.crop(box); stats=ImageStat.Stat(cut)
        hist=cut.histogram()
        return {"mae_8bit":sum(stats.mean)/3,
                "rmse_8bit":math.sqrt(sum(x*x for x in stats.rms)/3),
                "max_channel_error":max(hi for _,hi in stats.extrema),
                "channel_values_error_gt_16_fraction":sum(sum(hist[i*256+17:(i+1)*256]) for i in range(3))/(cut.width*cut.height*3)}
    boxes={"all":(0,0,w,h),"titlebar":(0,0,w,min(round(40*dpr),h)),"sky":(0,min(round(40*dpr),horizon-1),w,horizon),"water":(0,horizon,w,h)}
    if not deep:
        # Both regions are tied to the nominal 1040x740 composition, not
        # detected or shifted to artificially maximize a similarity score.
        boxes["caption_area"] = (round(w*90/1040),round(h*290/740),round(w*720/1040),horizon)
        boxes["reflection_area"] = (round(w*90/1040),horizon,round(w*720/1040),round(h*630/740))
    report={"kind":"cross_renderer_observation" if max_mae is None else "explicit_regression_gate","reference":Path(a_path).name,"candidate":Path(b_path).name,"size":[w,h],"zones":{k:score(v) for k,v in boxes.items()}}
    out.mkdir(parents=True,exist_ok=True)
    # Difference amplification is a *separate* labeled diagnostic; inputs remain unmodified.
    diff.point(lambda x:min(255,6*x)).save(out/"difference-6x.png")
    side=Image.new("RGB",(w*2,h));side.paste(a,(0,0));side.paste(b,(w,0));side.save(out/"reference-left_candidate-right.png")
    if max_mae is not None: report["limit_8bit"]=max_mae; report["passed"]=report["zones"]["all"]["mae_8bit"]<=max_mae
    (out/"metrics.json").write_text(json.dumps(report,ensure_ascii=False,indent=2),encoding="utf-8")
    return report

if __name__=="__main__":
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("reference",type=Path);p.add_argument("candidate",type=Path);p.add_argument("output_dir",type=Path)
    p.add_argument("--dpr",type=float,default=1);p.add_argument("--deep",action="store_true");p.add_argument("--max-mae",type=float)
    a=p.parse_args();r=compare(a.reference,a.candidate,a.output_dir,a.deep,a.max_mae,a.dpr)
    print(json.dumps(r,ensure_ascii=False,indent=2))
    raise SystemExit(0 if r.get("passed",True) else 1)
