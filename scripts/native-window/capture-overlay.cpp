// Windows Graphics Capture probe. Only accepts the overlay of a QA-launched PID.
// Caller passes PID, HWND, new output directory, milliseconds. No desktop frames.
// Optional --cadence logs WGC time and pixel changes without saving the frames.
#define NOMINMAX
#include <windows.h>
#include <d3d11.h>
#include <winrt/Windows.Foundation.h>
#include <winrt/Windows.Graphics.Capture.h>
#include <winrt/Windows.Graphics.DirectX.Direct3D11.h>
#include <windows.graphics.capture.interop.h>
#include <windows.graphics.directx.direct3d11.interop.h>
#include <algorithm>
#include <chrono>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <memory>
#include <vector>

using namespace winrt;
using namespace winrt::Windows::Graphics;
using namespace winrt::Windows::Graphics::Capture;
using namespace winrt::Windows::Graphics::DirectX;
using namespace std::chrono;

int wmain(int argc, wchar_t** argv) try {
    const bool cadence = argc == 6 && std::wstring_view(argv[5]) == L"--cadence";
    if (argc != 5 && !cadence) return 2;
    init_apartment(apartment_type::multi_threaded);
    auto window = reinterpret_cast<HWND>(std::stoull(argv[2]));
    const auto pid = std::stoul(argv[1]);
    const std::filesystem::path root(argv[3]);
    const auto duration = std::stoi(argv[4]);
    auto matches = [&] {
        DWORD actual{};
        wchar_t title[100]{};
        return pid && GetWindowThreadProcessId(window, &actual) && actual == pid &&
            GetWindowTextW(window, title, ARRAYSIZE(title)) &&
            std::wstring_view(title) == L"DanmakuVoice \u00b7 Overlay";
    };
    if (!matches() || duration < 100 || duration > 120000 ||
        !std::filesystem::create_directory(root) || !GraphicsCaptureSession::IsSupported()) return 3;
    com_ptr<ID3D11Device> device;
    com_ptr<ID3D11DeviceContext> ctx;
    check_hresult(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr,
        D3D11_CREATE_DEVICE_BGRA_SUPPORT, nullptr, 0, D3D11_SDK_VERSION,
        device.put(), nullptr, ctx.put()));
    winrt::Windows::Foundation::IInspectable wrapped;
    check_hresult(CreateDirect3D11DeviceFromDXGIDevice(
        device.as<IDXGIDevice>().get(), reinterpret_cast<::IInspectable**>(put_abi(wrapped))));
    auto interop = get_activation_factory<GraphicsCaptureItem, IGraphicsCaptureItemInterop>();
    GraphicsCaptureItem item{nullptr};
    check_hresult(interop->CreateForWindow(window, guid_of<GraphicsCaptureItem>(), put_abi(item)));
    const auto size = item.Size();
    auto pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        wrapped.as<Direct3D11::IDirect3DDevice>(), DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size);
    auto session = pool.CreateCaptureSession(item);
    session.IsCursorCaptureEnabled(false);
    if (!matches()) return 4;
    std::ofstream log(root / "frames.csv");
    if (!log) return 6;
    log << (cadence ? "ms,width,height,time100ns,changed,frame\n"
                    : "ms,width,height,alpha0,partial,opaque,frame,invalidAlpha,cornerInk\n");
    auto ready = std::make_shared<winrt::handle>(CreateEventW(nullptr,FALSE,FALSE,nullptr));
    if (!*ready) return 6;
    winrt::event_token notification{};
    notification = pool.FrameArrived([ready](auto const&,auto const&){
        SetEvent(ready->get());
    });
    session.StartCapture();
    const auto start = steady_clock::now();
    unsigned saved = 0;
    std::vector<uint8_t> previous;
    com_ptr<ID3D11Texture2D> staging;
    // Keep the same raw-file budget. Every frame still gets a row and
    // an alpha check. Reserve the last file for the real final image even
    // when a high-refresh display delivers more than 80 distinct frames.
    const auto saveRaw = [&] {
        std::ofstream file(root / (std::to_wstring(saved) + L".bgra"), std::ios::binary);
        file.write(reinterpret_cast<char const*>(previous.data()), previous.size());
        return file.good();
    };
    while (steady_clock::now() - start < milliseconds(duration)) {
        if (!matches()) return 5;
        auto frame = pool.TryGetNextFrame();
        if (!frame) {
            WaitForSingleObject(ready->get(),40);
            continue;
        }
        auto access = frame.Surface().as<::Windows::Graphics::DirectX::Direct3D11::IDirect3DDxgiInterfaceAccess>();
        com_ptr<ID3D11Texture2D> source;
        check_hresult(access->GetInterface(__uuidof(ID3D11Texture2D), source.put_void()));
        D3D11_TEXTURE2D_DESC desc{};
        source->GetDesc(&desc);
        if (desc.Width != UINT(size.Width) || desc.Height != UINT(size.Height)) return 6;
        if (!staging) {
            desc.BindFlags = desc.MiscFlags = 0;
            desc.Usage = D3D11_USAGE_STAGING;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
            check_hresult(device->CreateTexture2D(&desc, nullptr, staging.put()));
        }
        ctx->CopyResource(staging.get(), source.get());
        D3D11_MAPPED_SUBRESOURCE mapped{};
        check_hresult(ctx->Map(staging.get(), 0, D3D11_MAP_READ, 0, &mapped));
        const size_t stride = 4ULL * desc.Width;
        if (cadence) {
            // Independent quality run. Do not record GPU costs while reading back.
            bool changed = previous.size() != stride*desc.Height;
            if (changed) previous.resize(stride*desc.Height);
            for (uint32_t y=0; y<desc.Height; ++y) {
                const auto line = static_cast<uint8_t*>(mapped.pData)+y*mapped.RowPitch;
                auto dest = previous.data()+y*stride;
                if (changed || memcmp(dest,line,stride)) {
                    changed = true;
                    memcpy(dest,line,stride);
                }
            }
            ctx->Unmap(staging.get(),0);
            if (changed) ++saved;
            log << duration_cast<milliseconds>(steady_clock::now()-start).count() << ','
                << desc.Width << ',' << desc.Height << ',' << frame.SystemRelativeTime().count()
                << ',' << changed << ',' << saved << '\n';
            continue;
        }
        std::vector<uint8_t> bytes(stride * desc.Height);
        for (uint32_t y=0; y<desc.Height; ++y)
            memcpy(bytes.data()+y*stride, static_cast<uint8_t*>(mapped.pData)+y*mapped.RowPitch, stride);
        ctx->Unmap(staging.get(), 0);
        // The two-slot pool must be able to receive the end of a fade
        // while we check pixels and write files. Never sleep with a frame.
        access = nullptr;
        source = nullptr;
        frame.Close();
        size_t counts[256]{};
        size_t invalid = 0, corner = 0;
        for (size_t i=3; i<bytes.size(); i+=4) {
            ++counts[bytes[i]];
            // WGC returns premultiplied BGRA. Catch the OS border and
            // a missing first row, even when the alpha channel alone is zero.
            if (std::max({bytes[i-1],bytes[i-2],bytes[i-3]}) > bytes[i]+4) ++invalid;
            if (i % stride >= stride-32 && (bytes[i] || bytes[i-1] || bytes[i-2] || bytes[i-3])) ++corner;
        }
        if (previous != bytes) {
            ++saved;
            previous.swap(bytes);
            if (saved < 80 && !saveRaw()) return 7;
        }
        log << duration_cast<milliseconds>(steady_clock::now()-start).count() << ','
            << desc.Width << ',' << desc.Height << ',' << counts[0] << ','
            << desc.Width*desc.Height-counts[0]-counts[255] << ',' << counts[255] << ',' << saved
            << ',' << invalid << ',' << corner << std::endl;
    }
    pool.FrameArrived(notification);
    session.Close();
    pool.Close();
    if (!cadence && saved >= 80 && !saveRaw()) return 7;
    std::cout << (cadence ? "distinct WGC frames: " : "distinct consecutive frames: ") << saved << '\n';
    return saved ? 0 : 8;
} catch (hresult_error const& error) {
    std::wcerr << error.message().c_str() << '\n';
    return 9;
} catch (std::exception const& error) {
    std::cerr << error.what() << '\n';
    return 10;
}
