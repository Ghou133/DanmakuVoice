// DanmakuVoice synthetic foreground renderer. A dedicated test window only.
// No injection, window enumeration, display capture or real game is involved.
// CPU frame times are consecutive Present returns; DXGI presentation statistics
// are kept separately and may be unavailable for some monitor/driver pairs.
#define NOMINMAX
#include <windows.h>
#include <shellapi.h>
#include <wrl/client.h>
#include <d3d11.h>
#include <dwmapi.h>
#include <d3dcompiler.h>
#include <dxgi1_3.h>
#include <array>
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <filesystem>
#include <fstream>
#include <iomanip>
#include <stdexcept>
#include <string>
#include <vector>

using Microsoft::WRL::ComPtr;
namespace fs=std::filesystem;

constexpr UINT width=1920, height=1080;
constexpr char shader[]=R"HLSL(
cbuffer Config : register(b0) { uint frame; uint waves; float width; float height; };
float4 vertex_main(uint id:SV_VertexID):SV_POSITION {
    return float4(float2((id<<1)&2,id&2)*2.-1.,0.,1.);
}
float4 water(float4 xy:SV_POSITION):SV_TARGET {
    float2 q=(xy.xy-0.5*float2(width,height))/height;
    float t=frame/120.;
    float h=abs(q.y-.03);
    float2 p=float2(q.x, h);
    float3 sky=lerp(float3(.49,.43,.69),float3(.052,.083,.2),smoothstep(.0,.55,h));
    float w=0.,a=1.;
    float2 z=p*4.;
    // Sequential octave accumulation gives a stable workload per frame.
    [loop] for(uint i=0;i<waves;i++){
        float phase=t*(.12+.018*(i%5))+i*1.718;
        float2 d=float2(cos(z.y+phase),sin(z.x-phase));
        w+=a*sin(dot(z,d)*1.7+phase);
        z=mul(float2x2(.62,.84,-.84,.62),z)+d*.081+float2(.23,.16);
        a=max(.012,a*.925);
    }
    float haze=saturate(.58+w*.045);
    float2 moon=float2(q.x-.19,h-.19);
    float ripple=sin(q.y*420.+t*1.5+w)*.7+.3*sin(940.*q.y-.9*t+w);
    if(q.y>.03) {
        moon.x+=.13*ripple*h;
        sky=sky*.65+float3(.11,.15,.24)*haze;
    }
    float r=length(moon);
    float glow=exp(-6.*r);
    float3 color=sky*(.88+.2*haze)+float3(.68,.44,.41)*glow*.65;
    color=lerp(color,float3(1.,.91,.86),1.-smoothstep(.063,.065,r));
    return float4(saturate(color),1.);
}
)HLSL";

LRESULT CALLBACK proc(HWND w, UINT m, WPARAM p, LPARAM l) {
    if(m==WM_CLOSE || (m==WM_KEYDOWN && p==VK_ESCAPE)) { PostQuitMessage(1); return 0; }
    if(m==WM_ERASEBKGND) return 1;
    return DefWindowProcW(w,m,p,l);
}
static int64_t ticks() {
    LARGE_INTEGER now;
    QueryPerformanceCounter(&now);
    return now.QuadPart;
}
static void check(HRESULT hr) {
    if(FAILED(hr)) throw std::runtime_error("HRESULT "+std::to_string(hr));
}
static ComPtr<ID3DBlob> compile(const char* entry,const char* model) {
    ComPtr<ID3DBlob> blob,errors;
    HRESULT hr=D3DCompile(shader,sizeof(shader)-1,nullptr,nullptr,nullptr,entry,model,
                         D3DCOMPILE_OPTIMIZATION_LEVEL3|D3DCOMPILE_ENABLE_STRICTNESS,0,&blob,&errors);
    if(FAILED(hr) && errors) throw std::runtime_error(static_cast<const char*>(errors->GetBufferPointer()));
    check(hr);
    return blob;
}
// Read the current test window's conditions outside the measured interval.
// A 120-step shader time base does not imply a 120 Hz display. Do not
// infer scan-out from the desktop refresh setting or Present return times.
static void recordDisplay(HWND hwnd, std::ofstream& log) {
    RECT bounds{};
    MONITORINFO monitor{sizeof(MONITORINFO)};
    if(!GetWindowRect(hwnd,&bounds) ||
       !GetMonitorInfoW(MonitorFromWindow(hwnd,MONITOR_DEFAULTTONULL),&monitor) ||
       !(monitor.dwFlags&MONITORINFOF_PRIMARY) ||
       bounds.left<monitor.rcMonitor.left || bounds.right>monitor.rcMonitor.right ||
       bounds.top<monitor.rcMonitor.top || bounds.bottom>monitor.rcMonitor.bottom)
        throw std::runtime_error("foreground test surface outside primary display");
    DEVMODEW mode{};
    mode.dmSize=sizeof(mode);
    if(!EnumDisplaySettingsW(nullptr,ENUM_CURRENT_SETTINGS,&mode))
        throw std::runtime_error("no active display mode");
    DWM_TIMING_INFO t{};
    t.cbSize=sizeof(t);
    const auto hr=DwmGetCompositionTimingInfo(nullptr,&t);
    log<<ticks()<<' '<<GetDpiForWindow(hwnd)<<' '<<mode.dmPelsWidth<<' '<<mode.dmPelsHeight<<' '
       <<mode.dmDisplayFrequency<<' '<<hr<<' '<<t.rateRefresh.uiNumerator<<' '
       <<t.rateRefresh.uiDenominator<<' '<<t.cRefresh<<' '<<t.cFrame<<' '<<t.cFramesDisplayed<<std::endl;
    if(!log) throw std::runtime_error("cannot write display diagnostics");
}

struct Sample {
    int64_t before, after;
    UINT number;
    bool focused;
    DXGI_FRAME_STATISTICS stats;
    HRESULT result;
};

int WINAPI wWinMain(HINSTANCE instance,HINSTANCE,PWSTR,int) {
    int argc=0;
    auto argv=CommandLineToArgvW(GetCommandLineW(),&argc);
    if(argc!=5) return 2;
    const fs::path root=argv[1];
    int seconds=_wtoi(argv[2]), warmup=_wtoi(argv[3]), density=_wtoi(argv[4]);
    LocalFree(argv);
    if(seconds<5||seconds>180||warmup<2||warmup>30||density<1||density>192||
       !root.is_absolute()||fs::exists(root)||!fs::create_directory(root)) return 3;
    try{
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        LARGE_INTEGER freq;
        QueryPerformanceFrequency(&freq);
        auto hz=freq.QuadPart;
        WNDCLASSW wc{};
        wc.hInstance=instance;wc.lpszClassName=L"DanmakuVoice.QA.Graphics";
        wc.lpfnWndProc=proc; wc.hCursor=LoadCursor(nullptr,IDC_ARROW);
        if(!RegisterClassW(&wc)) return 4;
        HWND hwnd=CreateWindowExW(0,wc.lpszClassName,L"DanmakuVoice · 渲染测试",WS_POPUP,
            20,20,width,height,nullptr,nullptr,instance,nullptr);
        if(!hwnd) return 5;
        ComPtr<ID3D11Device> device;
        ComPtr<ID3D11DeviceContext> ctx;
        check(D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_HARDWARE,nullptr,0,nullptr,0,
            D3D11_SDK_VERSION,&device,nullptr,&ctx));
        ComPtr<IDXGIDevice> dx;
        check(device.As(&dx));
        ComPtr<IDXGIAdapter> adapter;
        check(dx->GetAdapter(&adapter));
        ComPtr<IDXGIFactory2> factory;
        check(adapter->GetParent(IID_PPV_ARGS(&factory)));
        DXGI_SWAP_CHAIN_DESC1 desc{};
        desc.Width=width; desc.Height=height; desc.Format=DXGI_FORMAT_R8G8B8A8_UNORM;
        desc.SampleDesc.Count=1; desc.BufferUsage=DXGI_USAGE_RENDER_TARGET_OUTPUT;
        desc.BufferCount=2; desc.SwapEffect=DXGI_SWAP_EFFECT_FLIP_DISCARD;
        desc.Flags=DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;
        ComPtr<IDXGISwapChain1> swap;
        check(factory->CreateSwapChainForHwnd(device.Get(),hwnd,&desc,nullptr,nullptr,&swap));
        check(factory->MakeWindowAssociation(hwnd,DXGI_MWA_NO_ALT_ENTER));
        ComPtr<IDXGISwapChain2> latency;
        check(swap.As(&latency));
        check(latency->SetMaximumFrameLatency(1));
        const auto ready=latency->GetFrameLatencyWaitableObject();
        if(!ready) return 6;
        ComPtr<ID3D11Texture2D> surface;
        check(swap->GetBuffer(0,IID_PPV_ARGS(&surface)));
        ComPtr<ID3D11RenderTargetView> view;
        check(device->CreateRenderTargetView(surface.Get(),nullptr,&view));
        auto code=compile("vertex_main","vs_5_0");
        ComPtr<ID3D11VertexShader> vs;
        check(device->CreateVertexShader(code->GetBufferPointer(),code->GetBufferSize(),nullptr,&vs));
        code=compile("water","ps_5_0");
        ComPtr<ID3D11PixelShader> ps;
        check(device->CreatePixelShader(code->GetBufferPointer(),code->GetBufferSize(),nullptr,&ps));
        D3D11_BUFFER_DESC buffer{};
        buffer.ByteWidth=16; buffer.BindFlags=D3D11_BIND_CONSTANT_BUFFER;
        ComPtr<ID3D11Buffer> uniforms;
        check(device->CreateBuffer(&buffer,nullptr,&uniforms));
        D3D11_VIEWPORT viewport{0,0,float(width),float(height),0,1};
        ctx->RSSetViewports(1,&viewport);
        ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx->VSSetShader(vs.Get(),nullptr,0);
        ctx->PSSetShader(ps.Get(),nullptr,0);
        ctx->PSSetConstantBuffers(0,1,uniforms.GetAddressOf());
        ShowWindow(hwnd,SW_SHOWNORMAL);
        ShowWindow(hwnd,SW_SHOW);
        SetForegroundWindow(hwnd);
        std::vector<Sample> samples;
        samples.reserve((seconds+warmup+1)*480);
        std::ofstream(root/"ready.txt")<<GetCurrentProcessId()<<" "<<reinterpret_cast<uintptr_t>(hwnd);
        auto until=ticks()+30*hz;
        auto pump=[]{
            MSG m{};
            while(PeekMessageW(&m,nullptr,0,0,PM_REMOVE)){
                if(m.message==WM_QUIT) throw std::runtime_error("window closed");
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        };
        while(!fs::exists(root/"go")){
            if(ticks()>until) throw std::runtime_error("no start");
            pump();Sleep(5);
        }
        std::ofstream display(root/"display.txt");
        recordDisplay(hwnd,display);
        INT64 start=ticks();
        auto end=start+(seconds+warmup)*hz;
        UINT frame=0;
        while(ticks() < end) {
            pump();
            if(WaitForSingleObjectEx(ready,2000,FALSE)!=WAIT_OBJECT_0)
                throw std::runtime_error("frame latency wait timed out");
            bool focus=GetForegroundWindow()==hwnd && !IsIconic(hwnd) && IsWindowVisible(hwnd);
            struct Config {UINT frame,waves; float w,h;} data{frame++,UINT(density),float(width),float(height)};
            ctx->UpdateSubresource(uniforms.Get(),0,nullptr,&data,0,0);
            ctx->OMSetRenderTargets(1,view.GetAddressOf(),nullptr);
            ctx->Draw(3,0);
            Sample s{};
            s.before=ticks();
            HRESULT shown=swap->Present(1,0);
            s.after=ticks();
            if(shown!=S_OK) throw std::runtime_error("Present "+std::to_string(shown));
            s.focused=focus;
            check(swap->GetLastPresentCount(&s.number));
            s.result=swap->GetFrameStatistics(&s.stats);
            samples.push_back(s);
        }
        recordDisplay(hwnd,display);
        CloseHandle(ready);
        RECT client{};
        GetClientRect(hwnd,&client);
        if(client.right!=width||client.bottom!=height) return 7;
        std::ofstream out(root/"present.csv");
        out<<"qpc,ms,wait_ms,return_ms,measured,focused,present,stats_hr,shown,vblank,sync,sync_qpc\n";
        out<<std::fixed<<std::setprecision(6);
        int64_t previous=start;
        for(const auto& s: samples){
            out<<s.after<<','<<1000.*(s.after-start)/hz<<','<<1000.*(s.after-s.before)/hz<<','
               <<1000.*(s.after-previous)/hz<<','<<(previous>=start+warmup*hz)<<','<<s.focused
               <<','<<s.number<<','<<s.result<<',';
            if(SUCCEEDED(s.result)) out<<s.stats.PresentCount<<','<<s.stats.PresentRefreshCount<<','
                <<s.stats.SyncRefreshCount<<','<<s.stats.SyncQPCTime.QuadPart;
            else out<<",,,";
            out<<'\n';
            previous=s.after;
        }
        std::ofstream(root/"metrics.txt")<<width<<' '<<height<<' '<<hz<<' '<<start<<' '
            <<warmup<<' '<<seconds<<' '<<density<<' '<<samples.size()<<'\n';
        DestroyWindow(hwnd);
        return !out ? 8 : 0;
    }catch(const std::exception& e){
        std::ofstream(root/"error.txt")<<e.what();
        return 9;
    }
}
