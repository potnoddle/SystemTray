#include "TrayApp.h"
#include "NamedPipeServer.h"
#include "Logger.h"
#include "JsonHelper.h"
#include "IpcProtocol.h"
#include <winsock2.h>
#include <ws2tcpip.h>
#include <tlhelp32.h>
#include <shellapi.h>
#include <shlwapi.h>
#include <cmath>
#include <sstream>
#include <fstream>
#include <algorithm>

#pragma comment(lib, "ws2_32.lib")
#pragma comment(lib, "shell32.lib")
#pragma comment(lib, "shlwapi.lib")

static void DebugLog(const std::string& msg) {
    LOG_DEBUG(msg);
}

TrayApp* TrayApp::instance_ = nullptr;

namespace {
std::wstring ToWide(const std::string& s) {
    if (s.empty()) return {};
    int n = MultiByteToWideChar(CP_UTF8, 0, s.data(), (int)s.size(), nullptr, 0);
    std::wstring w(n, L'\0');
    MultiByteToWideChar(CP_UTF8, 0, s.data(), (int)s.size(), w.data(), n);
    return w;
}
UINT g_taskbarCreated = 0;
}

TrayApp::TrayApp() {
    instance_ = this;
}

TrayApp::~TrayApp() {
    LOG_DEBUG("TrayApp destructor called");
    if (pipeServer_) {
        pipeServer_->Stop();
        pipeServer_.reset();
    }
    CleanupStatusBitmaps();
    if (nid_.hWnd && trayAdded_) {
        Shell_NotifyIconW(NIM_DELETE, &nid_);
        trayAdded_ = false;
    }
    CleanupTrayIcons();
    if (hMenu_) DestroyMenu(hMenu_);
    instance_ = nullptr;
}

static HBITMAP CreateCircleBitmap(COLORREF color, int size = 16) {
    HDC hScreenDC = GetDC(nullptr);
    HDC hMemDC = CreateCompatibleDC(hScreenDC);

    BITMAPINFO bi{};
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = size;
    bi.bmiHeader.biHeight = size;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;

    void* pBits = nullptr;
    HBITMAP hBmp = CreateDIBSection(hMemDC, &bi, DIB_RGB_COLORS, &pBits, nullptr, 0);
    if (!hBmp || !pBits) {
        DeleteDC(hMemDC);
        ReleaseDC(nullptr, hScreenDC);
        return nullptr;
    }

    DWORD* pixels = (DWORD*)pBits;
    float cx = (size - 1.0f) / 2.0f;
    float cy = (size - 1.0f) / 2.0f;
    float r = (size / 2.0f) - 2.5f;

    BYTE red = GetRValue(color);
    BYTE green = GetGValue(color);
    BYTE blue = GetBValue(color);

    for (int y = 0; y < size; ++y) {
        for (int x = 0; x < size; ++x) {
            float dx = x - cx;
            float dy = y - cy;
            float dist = std::sqrt(dx * dx + dy * dy);
            if (dist <= r) {
                float alpha = (dist <= r - 1.0f) ? 1.0f : (r - dist);
                BYTE a = (BYTE)(alpha * 255);
                pixels[y * size + x] = (a << 24) | (((BYTE)(red * alpha)) << 16) | (((BYTE)(green * alpha)) << 8) | ((BYTE)(blue * alpha));
            } else {
                pixels[y * size + x] = 0;
            }
        }
    }

    DeleteDC(hMemDC);
    ReleaseDC(nullptr, hScreenDC);
    return hBmp;
}

void TrayApp::InitStatusBitmaps() {
    if (!hBmpRunning_)  hBmpRunning_  = CreateCircleBitmap(RGB(34, 197, 94));  // Vibrant Green
    if (!hBmpStarting_) hBmpStarting_ = CreateCircleBitmap(RGB(250, 204, 21)); // Vibrant Yellow
    if (!hBmpStopping_) hBmpStopping_ = CreateCircleBitmap(RGB(250, 204, 21)); // Vibrant Yellow
    if (!hBmpStopped_)  hBmpStopped_  = CreateCircleBitmap(RGB(239, 68, 68));   // Vibrant Red
}

void TrayApp::CleanupStatusBitmaps() {
    if (hBmpRunning_)  { DeleteObject(hBmpRunning_);  hBmpRunning_ = nullptr; }
    if (hBmpStarting_) { DeleteObject(hBmpStarting_); hBmpStarting_ = nullptr; }
    if (hBmpStopping_) { DeleteObject(hBmpStopping_); hBmpStopping_ = nullptr; }
    if (hBmpStopped_)  { DeleteObject(hBmpStopped_);  hBmpStopped_ = nullptr; }
}

HBITMAP TrayApp::GetStateBitmap(ServiceState state) {
    switch (state) {
        case ServiceState::Running:  return hBmpRunning_;
        case ServiceState::Starting: return hBmpStarting_;
        case ServiceState::Stopping: return hBmpStopping_;
        case ServiceState::Stopped:
        default:                     return hBmpStopped_;
    }
}

static HICON CreateStatusTrayIcon(HICON baseIcon, COLORREF dotColor, int size = 32) {
    if (!baseIcon) return nullptr;

    HDC hScreenDC = GetDC(nullptr);
    HDC hDCBlack = CreateCompatibleDC(hScreenDC);
    HDC hDCWhite = CreateCompatibleDC(hScreenDC);

    BITMAPINFO bi{};
    bi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bi.bmiHeader.biWidth = size;
    bi.bmiHeader.biHeight = -size; // top-down
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;

    DWORD* blackBits = nullptr;
    DWORD* whiteBits = nullptr;
    DWORD* outBits = nullptr;

    HBITMAP hBmpBlack = CreateDIBSection(hScreenDC, &bi, DIB_RGB_COLORS, (void**)&blackBits, nullptr, 0);
    HBITMAP hBmpWhite = CreateDIBSection(hScreenDC, &bi, DIB_RGB_COLORS, (void**)&whiteBits, nullptr, 0);
    HBITMAP hBmpColor = CreateDIBSection(hScreenDC, &bi, DIB_RGB_COLORS, (void**)&outBits, nullptr, 0);

    if (!hBmpBlack || !hBmpWhite || !hBmpColor || !blackBits || !whiteBits || !outBits) {
        if (hBmpBlack) DeleteObject(hBmpBlack);
        if (hBmpWhite) DeleteObject(hBmpWhite);
        if (hBmpColor) DeleteObject(hBmpColor);
        DeleteDC(hDCBlack);
        DeleteDC(hDCWhite);
        ReleaseDC(nullptr, hScreenDC);
        return nullptr;
    }

    const int totalPixels = size * size;
    std::fill_n(blackBits, totalPixels, 0x00000000u);
    std::fill_n(whiteBits, totalPixels, 0x00FFFFFFu);

    HGDIOBJ oldBlack = SelectObject(hDCBlack, hBmpBlack);
    DrawIconEx(hDCBlack, 0, 0, baseIcon, size, size, 0, nullptr, DI_NORMAL);
    SelectObject(hDCBlack, oldBlack);

    HGDIOBJ oldWhite = SelectObject(hDCWhite, hBmpWhite);
    DrawIconEx(hDCWhite, 0, 0, baseIcon, size, size, 0, nullptr, DI_NORMAL);
    SelectObject(hDCWhite, oldWhite);

    GdiFlush();

    const int maskStride = ((size + 15) / 16) * 2;
    std::vector<BYTE> maskBytes(maskStride * size, 0);

    // Bottom-right traffic-light badge geometry (at 32x32 base resolution)
    const float cx = size * (22.5f / 32.0f);
    const float cy = size * (22.5f / 32.0f);
    const float rOuter = size * (9.0f / 32.0f);
    const float rInner = size * (7.0f / 32.0f);
    const float hlCx = cx - size * (2.3f / 32.0f);
    const float hlCy = cy - size * (2.3f / 32.0f);
    const float hlRadius = size * (2.2f / 32.0f);

    const float dotBaseR = (float)GetRValue(dotColor);
    const float dotBaseG = (float)GetGValue(dotColor);
    const float dotBaseB = (float)GetBValue(dotColor);

    for (int y = 0; y < size; ++y) {
        for (int x = 0; x < size; ++x) {
            const int idx = y * size + x;
            const DWORD bp = blackBits[idx];
            const DWORD wp = whiteBits[idx];

            const int br = (bp >> 16) & 0xFF;
            const int bg = (bp >> 8) & 0xFF;
            const int bb = bp & 0xFF;

            const int wr = (wp >> 16) & 0xFF;
            const int wg = (wp >> 8) & 0xFF;
            const int wb = wp & 0xFF;

            const int diff = ((wr - br) + (wg - bg) + (wb - bb)) / 3;
            const int aInt = std::clamp(255 - diff, 0, 255);
            const float baseA = aInt / 255.0f;
            const float baseR = (aInt > 0) ? std::clamp(br * 255.0f / aInt, 0.0f, 255.0f) : 0.0f;
            const float baseG = (aInt > 0) ? std::clamp(bg * 255.0f / aInt, 0.0f, 255.0f) : 0.0f;
            const float baseB = (aInt > 0) ? std::clamp(bb * 255.0f / aInt, 0.0f, 255.0f) : 0.0f;

            const float dx = x - cx;
            const float dy = y - cy;
            const float dist = std::sqrt(dx * dx + dy * dy);

            const float bezelAlpha = std::clamp(rOuter - dist, 0.0f, 1.0f);
            const float dotAlpha = std::clamp(rInner - dist, 0.0f, 1.0f);

            const float hx = x - hlCx;
            const float hy = y - hlCy;
            const float hdist = std::sqrt(hx * hx + hy * hy);
            const float spec = std::clamp((hlRadius - hdist) / hlRadius, 0.0f, 1.0f) * 0.35f;

            const float dotR = dotBaseR * (1.0f - spec) + 255.0f * spec;
            const float dotG = dotBaseG * (1.0f - spec) + 255.0f * spec;
            const float dotB = dotBaseB * (1.0f - spec) + 255.0f * spec;

            const float badgeR = dotR * dotAlpha + 18.0f * (1.0f - dotAlpha);
            const float badgeG = dotG * dotAlpha + 20.0f * (1.0f - dotAlpha);
            const float badgeB = dotB * dotAlpha + 26.0f * (1.0f - dotAlpha);
            const float badgeA = bezelAlpha;

            const float outA = badgeA + baseA * (1.0f - badgeA);
            float outR = 0.0f, outG = 0.0f, outB = 0.0f;
            if (outA > 0.001f) {
                const float bgFactor = baseA * (1.0f - badgeA);
                outR = (badgeR * badgeA + baseR * bgFactor) / outA;
                outG = (badgeG * badgeA + baseG * bgFactor) / outA;
                outB = (badgeB * badgeA + baseB * bgFactor) / outA;
            }

            const BYTE aByte = (BYTE)std::clamp((int)std::lround(outA * 255.0f), 0, 255);
            const BYTE rByte = (BYTE)std::clamp((int)std::lround(outR), 0, 255);
            const BYTE gByte = (BYTE)std::clamp((int)std::lround(outG), 0, 255);
            const BYTE bByte = (BYTE)std::clamp((int)std::lround(outB), 0, 255);

            outBits[idx] = ((DWORD)aByte << 24) | ((DWORD)rByte << 16) | ((DWORD)gByte << 8) | (DWORD)bByte;
            if (aByte == 0) {
                maskBytes[y * maskStride + (x >> 3)] |= (BYTE)(0x80 >> (x & 7));
            }
        }
    }

    HBITMAP hBmpMask = CreateBitmap(size, size, 1, 1, maskBytes.data());
    ICONINFO ii{};
    ii.fIcon = TRUE;
    ii.hbmMask = hBmpMask;
    ii.hbmColor = hBmpColor;
    HICON hResult = hBmpMask ? CreateIconIndirect(&ii) : nullptr;

    if (hBmpMask) DeleteObject(hBmpMask);
    DeleteObject(hBmpColor);
    DeleteObject(hBmpBlack);
    DeleteObject(hBmpWhite);
    DeleteDC(hDCBlack);
    DeleteDC(hDCWhite);
    ReleaseDC(nullptr, hScreenDC);

    return hResult;
}

void TrayApp::InitTrayIcons() {
    CleanupTrayIcons();

    hBaseIcon_ = (HICON)LoadImageW(hInst_, MAKEINTRESOURCEW(1), IMAGE_ICON, 32, 32, LR_DEFAULTCOLOR);
    if (hBaseIcon_) {
        ownsBaseIcon_ = true;
    } else {
        wchar_t exePath[MAX_PATH]{};
        GetModuleFileNameW(nullptr, exePath, MAX_PATH);
        PathRemoveFileSpecW(exePath);
        std::wstring icoPath = std::wstring(exePath) + L"\\gear.ico";
        hBaseIcon_ = (HICON)LoadImageW(nullptr, icoPath.c_str(), IMAGE_ICON, 32, 32, LR_LOADFROMFILE);
        if (hBaseIcon_) {
            ownsBaseIcon_ = true;
        } else {
            hBaseIcon_ = LoadIconW(nullptr, IDI_APPLICATION);
            ownsBaseIcon_ = false;
        }
    }

    hIconRunning_  = CreateStatusTrayIcon(hBaseIcon_, RGB(34, 197, 94));
    hIconStarting_ = CreateStatusTrayIcon(hBaseIcon_, RGB(250, 204, 21));
    hIconStopping_ = CreateStatusTrayIcon(hBaseIcon_, RGB(250, 204, 21));
    hIconStopped_  = CreateStatusTrayIcon(hBaseIcon_, RGB(239, 68, 68));
}

void TrayApp::CleanupTrayIcons() {
    if (hIconRunning_)  { DestroyIcon(hIconRunning_);  hIconRunning_ = nullptr; }
    if (hIconStarting_) { DestroyIcon(hIconStarting_); hIconStarting_ = nullptr; }
    if (hIconStopping_) { DestroyIcon(hIconStopping_); hIconStopping_ = nullptr; }
    if (hIconStopped_)  { DestroyIcon(hIconStopped_);  hIconStopped_ = nullptr; }
    if (hBaseIcon_ && ownsBaseIcon_) {
        DestroyIcon(hBaseIcon_);
    }
    hBaseIcon_ = nullptr;
    ownsBaseIcon_ = false;
}

HICON TrayApp::GetTrayStatusIcon(TrayStatus status) const {
    HICON icon = nullptr;
    switch (status) {
        case TrayStatus::Running:  icon = hIconRunning_;  break;
        case TrayStatus::Starting: icon = hIconStarting_; break;
        case TrayStatus::Stopping: icon = hIconStopping_; break;
        case TrayStatus::Stopped:
        default:                   icon = hIconStopped_;  break;
    }
    return icon ? icon : hBaseIcon_;
}

void TrayApp::UpdateTrayIcon(bool force) {
    size_t total = config_.services.size();
    size_t running = 0;
    size_t starting = 0;
    size_t stopping = 0;

    for (const auto& st : states_) {
        if (st.state == ServiceState::Running)       ++running;
        else if (st.state == ServiceState::Starting) ++starting;
        else if (st.state == ServiceState::Stopping) ++stopping;
    }

    TrayStatus status = TrayStatus::Stopped;
    std::wostringstream tip;
    if (starting > 0) {
        status = TrayStatus::Starting;
        tip << L"Service Manager \u2014 Starting (" << starting << L") | " << running << L"/" << total << L" running";
    } else if (stopping > 0) {
        status = TrayStatus::Stopping;
        tip << L"Service Manager \u2014 Stopping (" << stopping << L") | " << running << L"/" << total << L" running";
    } else if (running > 0) {
        status = TrayStatus::Running;
        tip << L"Service Manager \u2014 " << running << L"/" << total << L" running";
    } else {
        status = TrayStatus::Stopped;
        tip << L"Service Manager \u2014 All stopped (0/" << total << L")";
    }

    std::wstring tooltip = tip.str();
    if (!trayAdded_) return;
    if (!force && status == lastTrayStatus_ && tooltip == lastTrayTooltip_) {
        return;
    }

    lastTrayStatus_ = status;
    lastTrayTooltip_ = tooltip;

    nid_.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid_.hIcon = GetTrayStatusIcon(status);
    wcsncpy_s(nid_.szTip, tooltip.c_str(), _TRUNCATE);
    Shell_NotifyIconW(NIM_MODIFY, &nid_);
}

std::wstring TrayApp::GetConfigPath() const {
    wchar_t exePath[MAX_PATH]{};
    GetModuleFileNameW(nullptr, exePath, MAX_PATH);
    PathRemoveFileSpecW(exePath);

    std::wstring path = std::wstring(exePath) + L"\\services.yaml";
    if (PathFileExistsW(path.c_str()))
        return path;

    path = std::wstring(exePath) + L"\\config\\services.yaml";
    return path;
}

bool TrayApp::Init(HINSTANCE hInstance) {
    HDESK hDefault = OpenDesktopW(L"Default", 0, FALSE, GENERIC_ALL);
    if (hDefault) {
        SetThreadDesktop(hDefault);
        CloseDesktop(hDefault);
    }

    hInst_ = hInstance;
    g_taskbarCreated = RegisterWindowMessageW(L"TaskbarCreated");
    configPath_ = GetConfigPath();

    WNDCLASSEXW wc{};
    wc.cbSize = sizeof(WNDCLASSEXW);
    wc.lpfnWndProc = WndProc;
    wc.hInstance = hInstance;
    wc.lpszClassName = L"ServiceManagerClass";
    if (!RegisterClassExW(&wc)) {
        DebugLog("RegisterClassExW failed");
        return false;
    }

    hwnd_ = CreateWindowExW(0, L"ServiceManagerClass", L"Service Manager",
                            0, 0, 0, 0, 0, HWND_MESSAGE, nullptr, hInstance, nullptr);
    if (!hwnd_) {
        DebugLog("CreateWindowExW failed");
        return false;
    }

    auto cfg = LoadConfig(configPath_);
    if (!cfg) {
        CreateSampleConfig(configPath_);
        cfg = LoadConfig(configPath_);
    }
    if (cfg) config_ = *cfg;

    ZeroMemory(&nid_, sizeof(nid_));
    nid_.cbSize = sizeof(NOTIFYICONDATAW);
    nid_.hWnd = hwnd_;
    nid_.uID = 1;
    nid_.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid_.uCallbackMessage = WM_APP + 1;

    states_.resize(config_.services.size());
    InitTrayIcons();
    nid_.hIcon = GetTrayStatusIcon(TrayStatus::Stopped);
    wcscpy_s(nid_.szTip, L"Service Manager");

    if (!Shell_NotifyIconW(NIM_ADD, &nid_)) {
        DebugLog("Shell_NotifyIconW NIM_ADD failed");
        return false;
    }
    trayAdded_ = true;
    lastTrayStatus_ = TrayStatus::Stopped;
    lastTrayTooltip_ = L"Service Manager";

    // Initialize state tracker and apply initial traffic-light icon + tooltip
    UpdateServiceStates();

    // Start background state check timer (every 1.5 seconds)
    SetTimer(hwnd_, ID_TIMER_CHECK, 1500, nullptr);

    BuildMenu();
    DebugLog("BuildMenu completed successfully");

    // Start Named Pipe IPC Server
    pipeServer_ = std::make_unique<NamedPipeServer>([this](const std::string& req) {
        return HandleIpcRequest(req);
    });
    pipeServer_->Start();

    return true;
}

int TrayApp::Run() {
    MSG msg;
    DebugLog("Run(): entering GetMessage loop");
    while (GetMessageW(&msg, nullptr, 0, 0)) {
        std::ostringstream ss;
        ss << "Message received: " << msg.message << " (wParam=" << msg.wParam << ", lParam=" << msg.lParam << ")";
        DebugLog(ss.str());
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    std::ostringstream ss;
    ss << "Run(): GetMessage returned 0 (WM_QUIT), wParam=" << msg.wParam;
    DebugLog(ss.str());
    return (int)msg.wParam;
}

LRESULT CALLBACK TrayApp::MenuMsgFilterProc(int nCode, WPARAM wParam, LPARAM lParam) {
    if (nCode == MSGF_MENU && instance_) {
        MSG* pMsg = (MSG*)lParam;
        if (pMsg->message == WM_LBUTTONUP) {
            POINT pt = pMsg->pt;
            for (const auto& tm : instance_->trackedMenus_) {
                int count = GetMenuItemCount(tm.hMenu);
                for (int pos = 0; pos < count; ++pos) {
                    RECT rc{};
                    if (GetMenuItemRect(pMsg->hwnd, tm.hMenu, pos, &rc)) {
                        if (PtInRect(&rc, pt)) {
                            if (pos < (int)tm.serviceIndexByPos.size()) {
                                int svcIdx = tm.serviceIndexByPos[pos];
                                if (svcIdx >= 0) {
                                    // Found the clicked service item! Close the menu and toggle service
                                    EndMenu();
                                    instance_->ToggleService((size_t)svcIdx);
                                    return 1; // Handled
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    return CallNextHookEx(instance_ ? instance_->hMsgHook_ : nullptr, nCode, wParam, lParam);
}

LRESULT CALLBACK TrayApp::WndProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam) {
    if (!instance_) return DefWindowProcW(hwnd, msg, wParam, lParam);

    if (g_taskbarCreated && msg == g_taskbarCreated) {
        Shell_NotifyIconW(NIM_ADD, &instance_->nid_);
        instance_->trayAdded_ = true;
        instance_->UpdateTrayIcon(true);
        return 0;
    }

    switch (msg) {
    case WM_TIMER:
        if (wParam == ID_TIMER_CHECK) {
            instance_->UpdateServiceStates();
        }
        return 0;
    case WM_APP + 1:
        instance_->OnTrayIcon(lParam);
        return 0;
    case WM_COMMAND: {
        UINT id = LOWORD(wParam);
        auto it = instance_->menuMap_.find(id);
        if (it != instance_->menuMap_.end()) {
            const auto& e = it->second;
            if (e.type == MenuEntry::ServiceToggle) {
                instance_->ToggleService(e.serviceIndex);
            }
            else if (e.type == MenuEntry::ServiceStart) {
                instance_->StartServiceItem(e.serviceIndex);
            }
            else if (e.type == MenuEntry::ServiceStop) {
                instance_->StopServiceItem(e.serviceIndex);
            }
            else if (e.type == MenuEntry::ServiceRestart) {
                instance_->RestartServiceItem(e.serviceIndex);
            }
            else if (e.type == MenuEntry::ServiceOpen) {
                const auto& s = instance_->config_.services[e.serviceIndex];
                std::string target = s.open;
                if (target.empty() && s.checkPort > 0) {
                    target = "http://127.0.0.1:" + std::to_string(s.checkPort);
                }
                instance_->OpenUrlOrCommand(target, s.name);
            }
            else if (e.type == MenuEntry::GroupStartAll) {
                for (size_t i = 0; i < instance_->config_.services.size(); ++i) {
                    const auto& s = instance_->config_.services[i];
                    if (s.group == e.groupName) {
                        instance_->StartServiceItem(i);
                    }
                }
            }
            else if (e.type == MenuEntry::GroupStopAll) {
                for (size_t i = 0; i < instance_->config_.services.size(); ++i) {
                    const auto& s = instance_->config_.services[i];
                    if (s.group == e.groupName) {
                        instance_->StopServiceItem(i);
                    }
                }
            }
        }
        else if (id == ID_RELOAD) {
            instance_->ReloadConfig();
        }
        else if (id == ID_OPEN_CONFIG) {
            instance_->OpenConfigFolder();
        }
        else if (id == ID_EXIT) {
            LOG_INFO("ID_EXIT clicked, calling PostQuitMessage(0)");
            PostQuitMessage(0);
        }
        return 0;
    }
    case WM_USER_IPC_START:
        instance_->StartServiceItem(static_cast<size_t>(wParam));
        return 0;
    case WM_USER_IPC_STOP:
        instance_->StopServiceItem(static_cast<size_t>(wParam));
        return 0;
    case WM_USER_IPC_RESTART:
        instance_->RestartServiceItem(static_cast<size_t>(wParam));
        return 0;
    case WM_USER_IPC_START_GROUP: {
        std::unique_ptr<std::string> pGroup(reinterpret_cast<std::string*>(lParam));
        if (pGroup) {
            for (size_t i = 0; i < instance_->config_.services.size(); ++i) {
                if (instance_->config_.services[i].group == *pGroup) {
                    instance_->StartServiceItem(i);
                }
            }
        }
        return 0;
    }
    case WM_USER_IPC_STOP_GROUP: {
        std::unique_ptr<std::string> pGroup(reinterpret_cast<std::string*>(lParam));
        if (pGroup) {
            for (size_t i = 0; i < instance_->config_.services.size(); ++i) {
                if (instance_->config_.services[i].group == *pGroup) {
                    instance_->StopServiceItem(i);
                }
            }
        }
        return 0;
    }
    case WM_DESTROY:
        LOG_INFO("WM_DESTROY received, calling PostQuitMessage(0)");
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(hwnd, msg, wParam, lParam);
}

void TrayApp::OnTrayIcon(LPARAM lParam) {
    if (lParam == WM_RBUTTONUP || lParam == WM_LBUTTONUP || lParam == WM_CONTEXTMENU) {
        ShowContextMenu();
    }
}

void TrayApp::ShowContextMenu() {
    UpdateServiceStates();
    BuildMenu();

    hMsgHook_ = SetWindowsHookExW(WH_MSGFILTER, MenuMsgFilterProc, nullptr, GetCurrentThreadId());

    POINT pt;
    GetCursorPos(&pt);
    SetForegroundWindow(hwnd_);
    TrackPopupMenu(hMenu_, TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd_, nullptr);

    if (hMsgHook_) {
        UnhookWindowsHookEx(hMsgHook_);
        hMsgHook_ = nullptr;
    }

    PostMessageW(hwnd_, WM_NULL, 0, 0);
}

void TrayApp::BuildMenu() {
    if (hMenu_) {
        DestroyMenu(hMenu_);
        hMenu_ = nullptr;
    }
    menuMap_.clear();
    trackedMenus_.clear();

    hMenu_ = CreatePopupMenu();
    if (!hMenu_) return;

    TrackedMenuInfo rootTracked;
    rootTracked.hMenu = hMenu_;

    InitStatusBitmaps();

    std::map<std::string, std::vector<size_t>> grouped;
    std::vector<size_t> ungrouped;

    for (size_t i = 0; i < config_.services.size(); ++i) {
        const auto& s = config_.services[i];
        if (!s.group.empty())
            grouped[s.group].push_back(i);
        else
            ungrouped.push_back(i);
    }

    UINT nextId = ID_BASE_SERVICE;

    for (size_t idx : ungrouped) {
        const auto& s = config_.services[idx];
        ServiceState st = GetServiceState(idx);

        HMENU sub = CreatePopupMenu();
        UINT startId   = nextId++;
        UINT stopId    = nextId++;
        UINT restartId = nextId++;
        UINT openId    = nextId++;

        UINT startFlags   = MF_STRING;
        UINT stopFlags    = MF_STRING;
        UINT restartFlags = MF_STRING;
        UINT openFlags    = MF_STRING;

        if (st == ServiceState::Running) {
            startFlags |= MF_GRAYED;
        } else if (st == ServiceState::Starting) {
            startFlags   |= MF_GRAYED;
            restartFlags |= MF_GRAYED;
        } else if (st == ServiceState::Stopping) {
            stopFlags    |= MF_GRAYED;
            restartFlags |= MF_GRAYED;
            openFlags    |= MF_GRAYED;
        } else {
            stopFlags    |= MF_GRAYED;
            restartFlags |= MF_GRAYED;
            openFlags    |= MF_GRAYED;
        }

        // Check if an open target is configured or inferrable from check_port
        bool hasOpen = !s.open.empty() || s.checkPort > 0;

        AppendMenuW(sub, startFlags,   startId,   L"Start");
        AppendMenuW(sub, stopFlags,    stopId,    L"Stop");
        AppendMenuW(sub, restartFlags, restartId, L"Restart");
        if (hasOpen) {
            AppendMenuW(sub, openFlags,  openId,  L"Open Web UI");
            menuMap_[openId]   = { MenuEntry::ServiceOpen,  idx, {} };
        }
        menuMap_[startId]   = { MenuEntry::ServiceStart,   idx, {} };
        menuMap_[stopId]    = { MenuEntry::ServiceStop,    idx, {} };
        menuMap_[restartId] = { MenuEntry::ServiceRestart, idx, {} };

        // Make the service item itself clickable as the default double/single click action (Toggle Start/Stop)
        UINT toggleId = nextId++;
        menuMap_[toggleId] = { MenuEntry::ServiceToggle, idx, {} };

        std::wstring name = ToWide(s.name);
        AppendMenuW(hMenu_, MF_STRING | MF_POPUP, (UINT_PTR)sub, name.c_str());
        rootTracked.serviceIndexByPos.push_back((int)idx);

        // Attach crisp native color dot bitmap and assign default toggle command ID
        MENUITEMINFOW mii{};
        mii.cbSize = sizeof(MENUITEMINFOW);
        mii.fMask = MIIM_BITMAP | MIIM_ID;
        mii.wID = toggleId;
        mii.hbmpItem = GetStateBitmap(st);
        UINT itemPos = static_cast<UINT>(GetMenuItemCount(hMenu_) - 1);
        SetMenuItemInfoW(hMenu_, itemPos, TRUE, &mii);
        SetMenuDefaultItem(sub, (st == ServiceState::Running || st == ServiceState::Starting) ? stopId : startId, FALSE);
    }

    for (const auto& [gname, indices] : grouped) {
        HMENU groupMenu = CreatePopupMenu();

        TrackedMenuInfo groupTracked;
        groupTracked.hMenu = groupMenu;

        std::string title = gname;
        auto it = config_.groups.find(gname);
        if (it != config_.groups.end() && !it->second.description.empty())
            title = it->second.description;

        // Individual services first
        for (size_t idx : indices) {
            const auto& s = config_.services[idx];
            ServiceState st = GetServiceState(idx);

            HMENU sub = CreatePopupMenu();
            UINT startId   = nextId++;
            UINT stopId    = nextId++;
            UINT restartId = nextId++;
            UINT openId    = nextId++;

            UINT startFlags   = MF_STRING;
            UINT stopFlags    = MF_STRING;
            UINT restartFlags = MF_STRING;
            UINT openFlags    = MF_STRING;

            if (st == ServiceState::Running) {
                startFlags |= MF_GRAYED;
            } else if (st == ServiceState::Starting) {
                startFlags   |= MF_GRAYED;
                restartFlags |= MF_GRAYED;
            } else if (st == ServiceState::Stopping) {
                stopFlags    |= MF_GRAYED;
                restartFlags |= MF_GRAYED;
                openFlags    |= MF_GRAYED;
            } else {
                stopFlags    |= MF_GRAYED;
                restartFlags |= MF_GRAYED;
                openFlags    |= MF_GRAYED;
            }

            // Check if an open target is configured or inferrable from check_port
            bool hasOpen = !s.open.empty() || s.checkPort > 0;

            AppendMenuW(sub, startFlags,   startId,   L"Start");
            AppendMenuW(sub, stopFlags,    stopId,    L"Stop");
            AppendMenuW(sub, restartFlags, restartId, L"Restart");
            if (hasOpen) {
                AppendMenuW(sub, openFlags,  openId,  L"Open Web UI");
                menuMap_[openId]   = { MenuEntry::ServiceOpen,  idx, {} };
            }
            menuMap_[startId]   = { MenuEntry::ServiceStart,   idx, {} };
            menuMap_[stopId]    = { MenuEntry::ServiceStop,    idx, {} };
            menuMap_[restartId] = { MenuEntry::ServiceRestart, idx, {} };

            // Make the service item inside the group menu directly clickable (Toggle Start/Stop)
            UINT toggleId = nextId++;
            menuMap_[toggleId] = { MenuEntry::ServiceToggle, idx, {} };

            std::wstring name = ToWide(s.name);
            AppendMenuW(groupMenu, MF_STRING | MF_POPUP, (UINT_PTR)sub, name.c_str());
            groupTracked.serviceIndexByPos.push_back((int)idx);

            // Attach crisp native color dot bitmap and assign default toggle command ID
            MENUITEMINFOW mii{};
            mii.cbSize = sizeof(MENUITEMINFOW);
            mii.fMask = MIIM_BITMAP | MIIM_ID;
            mii.wID = toggleId;
            mii.hbmpItem = GetStateBitmap(st);
            UINT itemPos = static_cast<UINT>(GetMenuItemCount(groupMenu) - 1);
            SetMenuItemInfoW(groupMenu, itemPos, TRUE, &mii);
            SetMenuDefaultItem(sub, (st == ServiceState::Running || st == ServiceState::Starting) ? stopId : startId, FALSE);
        }

        // Start all / Stop all moved below the services
        AppendMenuW(groupMenu, MF_SEPARATOR, 0, nullptr);
        groupTracked.serviceIndexByPos.push_back(-1); // Separator

        UINT startAllId = nextId++;
        UINT stopAllId  = nextId++;
        AppendMenuW(groupMenu, MF_STRING, startAllId, L"Start all");
        groupTracked.serviceIndexByPos.push_back(-1); // Start all

        AppendMenuW(groupMenu, MF_STRING, stopAllId,  L"Stop all");
        groupTracked.serviceIndexByPos.push_back(-1); // Stop all

        menuMap_[startAllId] = { MenuEntry::GroupStartAll, 0, gname };
        menuMap_[stopAllId]  = { MenuEntry::GroupStopAll,  0, gname };

        std::wstring wtitle = ToWide(title);
        AppendMenuW(hMenu_, MF_STRING | MF_POPUP, (UINT_PTR)groupMenu, wtitle.c_str());
        rootTracked.serviceIndexByPos.push_back(-1); // Group popup item

        trackedMenus_.push_back(groupTracked);

        // Determine aggregate group status for the first-level menu:
        // - Yellow: ANY service is changing state (Starting/Stopping)
        // - Green:  ANY service is Running (none changing)
        // - Red:    NONE of the services are Running or changing
        size_t runningCount = 0;
        size_t startingCount = 0;
        size_t stoppingCount = 0;
        for (size_t idx : indices) {
            ServiceState st = GetServiceState(idx);
            if (st == ServiceState::Running)  runningCount++;
            if (st == ServiceState::Starting) startingCount++;
            if (st == ServiceState::Stopping) stoppingCount++;
        }

        HBITMAP hGroupBmp = hBmpStopped_; // None started -> Red
        if (startingCount > 0 || stoppingCount > 0) {
            hGroupBmp = hBmpStarting_;     // Changing state -> Yellow
        } else if (runningCount > 0) {
            hGroupBmp = hBmpRunning_;      // Any started -> Green
        }

        MENUITEMINFOW miiGroup{};
        miiGroup.cbSize = sizeof(MENUITEMINFOW);
        miiGroup.fMask = MIIM_BITMAP;
        miiGroup.hbmpItem = hGroupBmp;
        UINT groupPos = static_cast<UINT>(GetMenuItemCount(hMenu_) - 1);
        SetMenuItemInfoW(hMenu_, groupPos, TRUE, &miiGroup);
    }

    trackedMenus_.push_back(rootTracked);

    // Only add a separator if we actually have menu items above
    if (!ungrouped.empty() || !grouped.empty()) {
        AppendMenuW(hMenu_, MF_SEPARATOR, 0, nullptr);
    }
    AppendMenuW(hMenu_, MF_STRING, ID_RELOAD, L"Reload config");
    AppendMenuW(hMenu_, MF_STRING, ID_OPEN_CONFIG, L"Open config folder");
    AppendMenuW(hMenu_, MF_SEPARATOR, 0, nullptr);
    AppendMenuW(hMenu_, MF_STRING, ID_EXIT, L"Exit");
}

bool TrayApp::CheckServiceRunning(const ServiceItem& s) {
    if (s.checkPort > 0) {
        SOCKET sock = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
        if (sock == INVALID_SOCKET) return false;

        u_long mode = 1;
        ioctlsocket(sock, FIONBIO, &mode);

        sockaddr_in addr{};
        addr.sin_family = AF_INET;
        addr.sin_port = htons((u_short)s.checkPort);
        addr.sin_addr.s_addr = inet_addr("127.0.0.1");

        connect(sock, (sockaddr*)&addr, sizeof(addr));

        fd_set wset;
        FD_ZERO(&wset);
        FD_SET(sock, &wset);

        timeval tv{ 0, 80000 }; // 80ms timeout
        int sel = select(0, nullptr, &wset, nullptr, &tv);
        closesocket(sock);
        return (sel > 0);
    }

    if (!s.checkProcess.empty()) {
        HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if (snap == INVALID_HANDLE_VALUE) return false;

        PROCESSENTRY32W pe{ sizeof(pe) };
        bool found = false;

        std::wstring target = ToWide(s.checkProcess);
        std::transform(target.begin(), target.end(), target.begin(), ::tolower);

        if (Process32FirstW(snap, &pe)) {
            do {
                std::wstring cur = pe.szExeFile;
                std::transform(cur.begin(), cur.end(), cur.begin(), ::tolower);
                if (cur == target) {
                    found = true;
                    break;
                }
            } while (Process32NextW(snap, &pe));
        }
        CloseHandle(snap);
        return found;
    }

    return false;
}

TrayApp::ServiceState TrayApp::GetServiceState(size_t index) {
    if (index >= states_.size()) return ServiceState::Stopped;
    return states_[index].state;
}

std::vector<size_t> TrayApp::GetDependencyIndicesLocked(size_t index) const {
    std::vector<size_t> deps;
    if (index >= config_.services.size()) return deps;
    const auto& s = config_.services[index];

    auto addDep = [&](size_t j) {
        if (j == index) return;
        if (std::find(deps.begin(), deps.end(), j) == deps.end()) {
            deps.push_back(j);
        }
    };

    for (const auto& depName : s.dependsOn) {
        for (size_t j = 0; j < config_.services.size(); ++j) {
            if (config_.services[j].name == depName) {
                addDep(j);
                break;
            }
        }
    }

    bool isSelfDocker = (s.checkProcess == "com.docker.backend.exe" || s.name == "Docker Desktop");
    if (s.requiresDocker && !isSelfDocker) {
        for (size_t j = 0; j < config_.services.size(); ++j) {
            const auto& d = config_.services[j];
            if (d.checkProcess == "com.docker.backend.exe" || d.name == "Docker Desktop") {
                addDep(j);
                break;
            }
        }
    }

    return deps;
}

void TrayApp::StartServiceItem(size_t index) {
    std::set<size_t> visited;
    StartServiceItemInternal(index, visited);
    UpdateTrayIcon();
}

void TrayApp::StartServiceItemInternal(size_t index, std::set<size_t>& visited) {
    if (!visited.insert(index).second) return;

    ServiceItem svcCopy;
    ServiceState curState = ServiceState::Stopped;
    std::vector<size_t> deps;
    {
        std::lock_guard<std::mutex> lock(dataMutex_);
        if (index >= config_.services.size()) return;
        svcCopy = config_.services[index];
        if (index < states_.size()) {
            curState = states_[index].state;
        }
        deps = GetDependencyIndicesLocked(index);
    }

    // Idempotent check: already Running or Starting -> do not re-run start
    if (curState == ServiceState::Running || curState == ServiceState::Starting) {
        LOG_INFO("Skipping start for '" + svcCopy.name + "': already " +
                 (curState == ServiceState::Running ? "Running" : "Starting"));
        return;
    }

    // Also perform live check in case service started externally since last poll
    if (curState == ServiceState::Stopped && CheckServiceRunning(svcCopy)) {
        std::lock_guard<std::mutex> lock(dataMutex_);
        if (index < states_.size()) {
            states_[index].state = ServiceState::Running;
            states_[index].pendingStart = false;
        }
        LOG_INFO("Skipping start for '" + svcCopy.name + "': already running live");
        return;
    }

    // Ensure all dependencies are started first
    for (size_t depIdx : deps) {
        StartServiceItemInternal(depIdx, visited);
    }

    bool waitForDeps = false;
    std::string cmd;
    std::string name;
    {
        std::lock_guard<std::mutex> lock(dataMutex_);
        if (index >= config_.services.size() || index >= states_.size()) return;
        const auto& s = config_.services[index];
        cmd = s.start;
        name = s.name;

        for (size_t depIdx : deps) {
            if (depIdx < states_.size() && states_[depIdx].state != ServiceState::Running) {
                waitForDeps = true;
                break;
            }
        }

        DWORD now = GetTickCount();
        states_[index].state = ServiceState::Starting;
        states_[index].transitionStartTime = now;
        states_[index].pendingStart = waitForDeps;
        states_[index].pendingRestart = false;
        if (s.autoOpen) {
            states_[index].pendingAutoOpen = true;
        }
    }

    if (waitForDeps) {
        LOG_INFO("Queued start for '" + name + "': waiting for dependencies to become Running.");
    } else {
        RunCommand(cmd, name, "Start");
    }
}

void TrayApp::StopServiceItem(size_t index) {
    StopServiceItemInternal(index, false);
}

void TrayApp::StopServiceItemInternal(size_t index, bool keepPendingRestart) {
    std::string cmd;
    std::string name;
    {
        std::lock_guard<std::mutex> lock(dataMutex_);
        if (index >= config_.services.size()) return;
        const auto& s = config_.services[index];
        cmd = s.stop;
        name = s.name;
        if (index < states_.size()) {
            states_[index].state = ServiceState::Stopping;
            states_[index].transitionStartTime = GetTickCount();
            states_[index].pendingAutoOpen = false;
            states_[index].pendingStart = false;
            if (!keepPendingRestart) {
                states_[index].pendingRestart = false;
            }
        }
    }
    UpdateTrayIcon();
    RunCommand(cmd, name, "Stop");
}

void TrayApp::RestartServiceItem(size_t index) {
    ServiceState st = ServiceState::Stopped;
    std::string name;
    {
        std::lock_guard<std::mutex> lock(dataMutex_);
        if (index >= config_.services.size() || index >= states_.size()) return;
        st = states_[index].state;
        name = config_.services[index].name;
        if (st == ServiceState::Stopping) {
            states_[index].pendingRestart = true;
            LOG_INFO("Restart queued for '" + name + "' while stopping.");
            return;
        }
        if (st == ServiceState::Running || st == ServiceState::Starting) {
            states_[index].pendingRestart = true;
            states_[index].pendingStart = false;
        }
    }

    if (st == ServiceState::Running || st == ServiceState::Starting) {
        LOG_INFO("Restarting '" + name + "': stopping first.");
        StopServiceItemInternal(index, true);
    } else {
        LOG_INFO("Restarting '" + name + "': currently stopped, starting directly.");
        StartServiceItem(index);
    }
}

void TrayApp::ToggleService(size_t index) {
    if (index >= config_.services.size()) return;
    ServiceState st = GetServiceState(index);

    if (st == ServiceState::Running || st == ServiceState::Starting) {
        StopServiceItem(index);
    } else {
        StartServiceItem(index);
    }
}

void TrayApp::UpdateServiceStates() {
    static bool wsaInit = false;
    if (!wsaInit) {
        WSADATA wsa;
        WSAStartup(MAKEWORD(2, 2), &wsa);
        wsaInit = true;
    }

    std::vector<ServiceItem> servicesCopy;
    {
        std::lock_guard<std::mutex> lock(dataMutex_);
        servicesCopy = config_.services;
        if (states_.size() != servicesCopy.size()) {
            states_.resize(servicesCopy.size());
        }
    }

    std::vector<bool> runningResults(servicesCopy.size(), false);
    for (size_t i = 0; i < servicesCopy.size(); ++i) {
        runningResults[i] = CheckServiceRunning(servicesCopy[i]);
    }

    DWORD now = GetTickCount();
    std::vector<std::pair<std::string, std::string>> toOpen;
    std::vector<std::pair<std::string, std::string>> toStart;
    std::vector<size_t> toRestart;

    {
        std::lock_guard<std::mutex> lock(dataMutex_);
        if (states_.size() == servicesCopy.size()) {
            for (size_t i = 0; i < servicesCopy.size(); ++i) {
                const auto& s = servicesCopy[i];
                bool isRunning = runningResults[i];
                auto& cur = states_[i];
                DWORD startTimeoutMs = (s.requiresDocker || s.checkProcess == "com.docker.backend.exe" || s.name == "Docker Desktop")
                    ? 90000
                    : 15000;

                if (cur.state == ServiceState::Starting) {
                    if (cur.pendingStart) {
                        auto deps = GetDependencyIndicesLocked(i);
                        bool allDepsRunning = true;
                        bool anyDepFailed = false;
                        for (size_t depIdx : deps) {
                            if (depIdx < states_.size()) {
                                if (states_[depIdx].state != ServiceState::Running) {
                                    allDepsRunning = false;
                                    if (states_[depIdx].state == ServiceState::Stopped) {
                                        anyDepFailed = true;
                                    }
                                }
                            }
                        }

                        if (allDepsRunning) {
                            cur.pendingStart = false;
                            cur.transitionStartTime = now;
                            toStart.emplace_back(s.start, s.name);
                        } else if (anyDepFailed || now - cur.transitionStartTime > 120000) {
                            cur.pendingStart = false;
                            cur.pendingAutoOpen = false;
                            cur.state = ServiceState::Stopped;
                            LOG_WARN("Dependency startup failed or timed out for '" + s.name + "'");
                        }
                    } else if (isRunning) {
                        cur.state = ServiceState::Running;
                        if (cur.pendingAutoOpen) {
                            cur.pendingAutoOpen = false;
                            std::string target = s.open;
                            if (target.empty() && s.checkPort > 0) {
                                target = "http://127.0.0.1:" + std::to_string(s.checkPort);
                            }
                            if (!target.empty()) {
                                toOpen.emplace_back(target, s.name);
                            }
                        }
                    } else if (now - cur.transitionStartTime > startTimeoutMs) {
                        cur.state = ServiceState::Stopped;
                        cur.pendingAutoOpen = false;
                    }
                }
                else if (cur.state == ServiceState::Stopping) {
                    if (!isRunning) {
                        cur.state = ServiceState::Stopped;
                        cur.pendingAutoOpen = false;
                        if (cur.pendingRestart) {
                            cur.pendingRestart = false;
                            toRestart.push_back(i);
                        }
                    } else if (now - cur.transitionStartTime > 15000) { // 15s timeout
                        cur.state = ServiceState::Running;
                        cur.pendingRestart = false;
                    }
                }
                else {
                    cur.state = isRunning ? ServiceState::Running : ServiceState::Stopped;
                    if (!isRunning) {
                        cur.pendingAutoOpen = false;
                    }
                }
            }
        }
    }

    for (const auto& [cmd, name] : toStart) {
        RunCommand(cmd, name, "Start");
    }
    for (size_t idx : toRestart) {
        StartServiceItem(idx);
    }
    for (const auto& [target, name] : toOpen) {
        OpenUrlOrCommand(target, name);
    }

    UpdateTrayIcon();
}

void TrayApp::ReloadConfig() {
    auto cfg = LoadConfig(configPath_);
    if (!cfg) {
        ShowBalloon(L"Service Manager", L"Reload failed: could not read services.yaml (keeping previous config).");
        return;
    }
    {
        std::lock_guard<std::mutex> lock(dataMutex_);
        config_ = *cfg;
        states_.clear();
        states_.resize(config_.services.size());
    }
    UpdateServiceStates();
    BuildMenu();
    UpdateTrayIcon(true);

    nid_.uFlags = NIF_INFO;
    wcscpy_s(nid_.szInfoTitle, L"Service Manager");
    wcscpy_s(nid_.szInfo, L"Configuration reloaded.");
    nid_.dwInfoFlags = NIIF_INFO;
    Shell_NotifyIconW(NIM_MODIFY, &nid_);
    nid_.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
}

void TrayApp::RunCommand(const std::string& cmd, const std::string& name, const std::string& action) {
    if (cmd.empty()) return;
    LOG_INFO("Executing command [" + action + " " + name + "]: " + cmd);

    std::wstring full = L"cmd.exe /c " + ToWide(cmd);

    STARTUPINFOW si{ sizeof(si) };
    PROCESS_INFORMATION pi{};
    si.dwFlags = STARTF_USESHOWWINDOW;
    si.wShowWindow = SW_HIDE;

    std::vector<wchar_t> buf(full.begin(), full.end());
    buf.push_back(L'\0');

    if (CreateProcessW(nullptr, buf.data(), nullptr, nullptr, FALSE,
                       CREATE_NO_WINDOW, nullptr, nullptr, &si, &pi)) {
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        LOG_INFO("Process successfully launched for " + name);
    } else {
        DWORD err = GetLastError();
        LOG_ERROR("Failed to create process for " + name + " (error " + std::to_string(err) + ")");
        ShowBalloon(L"Failed to run command", ToWide(action + " " + name));
    }
}

void TrayApp::OpenUrlOrCommand(const std::string& target, const std::string& name) {
    if (target.empty()) return;

    std::string lower = target;
    std::transform(lower.begin(), lower.end(), lower.begin(), ::tolower);

    // Security: strictly allow http:// and https:// URLs only
    if (lower.rfind("http://", 0) == 0 || lower.rfind("https://", 0) == 0) {
        std::wstring wtarget = ToWide(target);
        HINSTANCE hRes = ShellExecuteW(nullptr, L"open", wtarget.c_str(), nullptr, nullptr, SW_SHOWNORMAL);
        if ((INT_PTR)hRes <= 32) {
            ShowBalloon(L"Failed to open Web UI", ToWide(name));
        }
    } else {
        LOG_WARN("Blocked non-HTTP open target for '" + name + "': " + target);
        ShowBalloon(L"Blocked unsafe open target", ToWide(name));
    }
}

void TrayApp::ShowBalloon(const std::wstring& title, const std::wstring& text) {
    NOTIFYICONDATAW n = nid_;
    n.uFlags = NIF_INFO;
    wcsncpy_s(n.szInfoTitle, title.c_str(), _TRUNCATE);
    wcsncpy_s(n.szInfo, text.c_str(), _TRUNCATE);
    n.dwInfoFlags = NIIF_WARNING;
    Shell_NotifyIconW(NIM_MODIFY, &n);
}

void TrayApp::OpenConfigFolder() {
    std::wstring dir = configPath_;
    auto pos = dir.find_last_of(L"\\/");
    if (pos != std::wstring::npos)
        dir = dir.substr(0, pos);

    ShellExecuteW(nullptr, L"open", dir.c_str(), nullptr, nullptr, SW_SHOWNORMAL);
}

std::string TrayApp::HandleIpcRequest(const std::string& reqJson) {
    std::string action = JsonHelper::GetStringField(reqJson, "action");
    LOG_INFO("IPC Action received: " + action);

    if (action == "list") {
        std::string filterGroup = JsonHelper::GetStringField(reqJson, "group");
        std::lock_guard<std::mutex> lock(dataMutex_);
        std::ostringstream ss;
        ss << "{\"status\":\"ok\",\"traffic_light\":\"" 
           << (lastTrayStatus_ == TrayStatus::Running ? "green" :
               (lastTrayStatus_ == TrayStatus::Starting || lastTrayStatus_ == TrayStatus::Stopping) ? "yellow" : "red")
           << "\",\"services\":[";

        bool first = true;
        for (size_t i = 0; i < config_.services.size(); ++i) {
            const auto& s = config_.services[i];
            if (!filterGroup.empty() && s.group != filterGroup) continue;
            if (!first) ss << ",";
            first = false;
            ServiceState st = (i < states_.size()) ? states_[i].state : ServiceState::Stopped;
            std::string stStr = (st == ServiceState::Running ? "Running" :
                                 st == ServiceState::Starting ? "Starting" :
                                 st == ServiceState::Stopping ? "Stopping" : "Stopped");
            ss << "{\"name\":\"" << JsonHelper::Escape(s.name) << "\""
               << ",\"group\":\"" << JsonHelper::Escape(s.group) << "\""
               << ",\"state\":\"" << stStr << "\""
               << ",\"port\":" << s.checkPort
               << ",\"process\":\"" << JsonHelper::Escape(s.checkProcess) << "\""
               << ",\"open\":\"" << JsonHelper::Escape(s.open) << "\"}";
        }
        ss << "]}";
        return ss.str();
    }
    else if (action == "get_service") {
        std::string target = JsonHelper::GetStringField(reqJson, "service");
        std::lock_guard<std::mutex> lock(dataMutex_);
        for (size_t i = 0; i < config_.services.size(); ++i) {
            const auto& s = config_.services[i];
            if (s.name == target) {
                ServiceState st = (i < states_.size()) ? states_[i].state : ServiceState::Stopped;
                std::string stStr = (st == ServiceState::Running ? "Running" :
                                     st == ServiceState::Starting ? "Starting" :
                                     st == ServiceState::Stopping ? "Stopping" : "Stopped");
                std::ostringstream ss;
                ss << "{\"status\":\"ok\",\"service\":{"
                   << "\"name\":\"" << JsonHelper::Escape(s.name) << "\""
                   << ",\"group\":\"" << JsonHelper::Escape(s.group) << "\""
                   << ",\"state\":\"" << stStr << "\""
                   << ",\"port\":" << s.checkPort
                   << ",\"process\":\"" << JsonHelper::Escape(s.checkProcess) << "\""
                   << ",\"open\":\"" << JsonHelper::Escape(s.open) << "\"}}";
                return ss.str();
            }
        }
        LOG_WARN("IPC get_service requested for unknown service: " + target);
        return "{\"status\":\"error\",\"error\":\"Service not found: " + JsonHelper::Escape(target) + "\"}";
    }
    else if (action == "status") {
        std::lock_guard<std::mutex> lock(dataMutex_);
        size_t running = 0, starting = 0, stopping = 0, stopped = 0;
        for (const auto& st : states_) {
            if (st.state == ServiceState::Running) running++;
            else if (st.state == ServiceState::Starting) starting++;
            else if (st.state == ServiceState::Stopping) stopping++;
            else stopped++;
        }
        std::ostringstream ss;
        ss << "{\"status\":\"ok\",\"traffic_light\":\""
           << (lastTrayStatus_ == TrayStatus::Running ? "green" :
               (lastTrayStatus_ == TrayStatus::Starting || lastTrayStatus_ == TrayStatus::Stopping) ? "yellow" : "red")
           << "\",\"total\":" << config_.services.size()
           << ",\"running\":" << running
           << ",\"starting\":" << starting
           << ",\"stopping\":" << stopping
           << ",\"stopped\":" << stopped << "}";
        return ss.str();
    }
    else if (action == "start") {
        std::string target = JsonHelper::GetStringField(reqJson, "service");
        int foundIdx = -1;
        ServiceState curSt = ServiceState::Stopped;
        {
            std::lock_guard<std::mutex> lock(dataMutex_);
            for (size_t i = 0; i < config_.services.size(); ++i) {
                if (config_.services[i].name == target) {
                    foundIdx = (int)i;
                    if (i < states_.size()) curSt = states_[i].state;
                    break;
                }
            }
        }
        if (foundIdx < 0) {
            LOG_WARN("IPC start requested for unknown service: " + target);
            return "{\"status\":\"error\",\"error\":\"Service not found: " + JsonHelper::Escape(target) + "\"}";
        }
        if (curSt == ServiceState::Running) {
            return "{\"status\":\"ok\",\"message\":\"" + JsonHelper::Escape(target) + " is already running (use restart to stop and start it)\"}";
        }
        if (curSt == ServiceState::Starting) {
            return "{\"status\":\"ok\",\"message\":\"" + JsonHelper::Escape(target) + " is already starting\"}";
        }
        PostMessageW(hwnd_, WM_USER_IPC_START, (WPARAM)foundIdx, 0);
        return "{\"status\":\"ok\",\"message\":\"Start initiated for " + JsonHelper::Escape(target) + "\"}";
    }
    else if (action == "stop") {
        std::string target = JsonHelper::GetStringField(reqJson, "service");
        int foundIdx = -1;
        {
            std::lock_guard<std::mutex> lock(dataMutex_);
            for (size_t i = 0; i < config_.services.size(); ++i) {
                if (config_.services[i].name == target) {
                    foundIdx = (int)i;
                    break;
                }
            }
        }
        if (foundIdx < 0) {
            LOG_WARN("IPC stop requested for unknown service: " + target);
            return "{\"status\":\"error\",\"error\":\"Service not found: " + JsonHelper::Escape(target) + "\"}";
        }
        PostMessageW(hwnd_, WM_USER_IPC_STOP, (WPARAM)foundIdx, 0);
        return "{\"status\":\"ok\",\"message\":\"Stop initiated for " + JsonHelper::Escape(target) + "\"}";
    }
    else if (action == "restart") {
        std::string target = JsonHelper::GetStringField(reqJson, "service");
        int foundIdx = -1;
        {
            std::lock_guard<std::mutex> lock(dataMutex_);
            for (size_t i = 0; i < config_.services.size(); ++i) {
                if (config_.services[i].name == target) {
                    foundIdx = (int)i;
                    break;
                }
            }
        }
        if (foundIdx < 0) {
            LOG_WARN("IPC restart requested for unknown service: " + target);
            return "{\"status\":\"error\",\"error\":\"Service not found: " + JsonHelper::Escape(target) + "\"}";
        }
        PostMessageW(hwnd_, WM_USER_IPC_RESTART, (WPARAM)foundIdx, 0);
        return "{\"status\":\"ok\",\"message\":\"Restart initiated for " + JsonHelper::Escape(target) + "\"}";
    }
    else if (action == "start_group") {
        std::string group = JsonHelper::GetStringField(reqJson, "group");
        LOG_INFO("IPC start_group requested for: " + group);
        PostMessageW(hwnd_, WM_USER_IPC_START_GROUP, 0, (LPARAM)new std::string(group));
        return "{\"status\":\"ok\",\"message\":\"Start group initiated for " + JsonHelper::Escape(group) + "\"}";
    }
    else if (action == "stop_group") {
        std::string group = JsonHelper::GetStringField(reqJson, "group");
        LOG_INFO("IPC stop_group requested for: " + group);
        PostMessageW(hwnd_, WM_USER_IPC_STOP_GROUP, 0, (LPARAM)new std::string(group));
        return "{\"status\":\"ok\",\"message\":\"Stop group initiated for " + JsonHelper::Escape(group) + "\"}";
    }
    else if (action == "reload") {
        LOG_INFO("IPC reload requested");
        PostMessageW(hwnd_, WM_COMMAND, ID_RELOAD, 0);
        return "{\"status\":\"ok\",\"message\":\"Configuration reload requested\"}";
    }

    LOG_WARN("IPC Unknown action received: " + action);
    return "{\"status\":\"error\",\"error\":\"Unknown action: " + JsonHelper::Escape(action) + "\"}";
}
