#pragma once

#include <winsock2.h>
#include <windows.h>
#include <string>
#include <vector>
#include <map>
#include <memory>
#include <mutex>
#include <set>
#include "Config.h"

class NamedPipeServer;

class TrayApp {
public:
    TrayApp();
    ~TrayApp();

    bool Init(HINSTANCE hInstance);
    int Run();

private:
    static LRESULT CALLBACK WndProc(HWND hwnd, UINT msg, WPARAM wParam, LPARAM lParam);
    static TrayApp* instance_;

    void OnTrayIcon(LPARAM lParam);
    void ShowContextMenu();
    void BuildMenu();
    void ReloadConfig();
    void RunCommand(const std::string& cmd, const std::string& name, const std::string& action);
    void OpenUrlOrCommand(const std::string& target, const std::string& name);
    void OpenConfigFolder();
    void ShowBalloon(const std::wstring& title, const std::wstring& text);
    std::wstring GetConfigPath() const;

    std::string HandleIpcRequest(const std::string& reqJson);

    enum class ServiceState {
        Stopped,
        Starting,
        Running,
        Stopping
    };

    enum class TrayStatus {
        Stopped,
        Starting,
        Stopping,
        Running
    };

    struct RuntimeServiceState {
        ServiceState state = ServiceState::Stopped;
        DWORD transitionStartTime = 0; // GetTickCount()
        bool pendingAutoOpen = false;  // Opened automatically once when reaching Running
        bool pendingStart = false;     // Queued behind dependency startup
        bool pendingRestart = false;   // Queued to start once stop completes
    };

    void UpdateServiceStates();
    ServiceState GetServiceState(size_t index);
    bool CheckServiceRunning(const ServiceItem& s);
    std::vector<size_t> GetDependencyIndicesLocked(size_t index) const;
    void StartServiceItem(size_t index);
    void StartServiceItemInternal(size_t index, std::set<size_t>& visited);
    void StopServiceItem(size_t index);
    void StopServiceItemInternal(size_t index, bool keepPendingRestart);
    void RestartServiceItem(size_t index);
    void ToggleService(size_t index);

    HINSTANCE hInst_ = nullptr;
    HWND hwnd_ = nullptr;
    NOTIFYICONDATAW nid_{};
    HMENU hMenu_ = nullptr;
    Config config_;
    std::wstring configPath_;
    std::vector<RuntimeServiceState> states_;
    std::mutex dataMutex_;
    std::unique_ptr<NamedPipeServer> pipeServer_;

    // Status dot bitmaps for native Win32 menus
    HBITMAP hBmpRunning_ = nullptr;
    HBITMAP hBmpStarting_ = nullptr;
    HBITMAP hBmpStopping_ = nullptr;
    HBITMAP hBmpStopped_ = nullptr;
    void InitStatusBitmaps();
    void CleanupStatusBitmaps();
    HBITMAP GetStateBitmap(ServiceState state);

    // Pre-composited system tray icons with traffic-light status badge
    HICON hBaseIcon_ = nullptr;
    bool ownsBaseIcon_ = false;
    HICON hIconRunning_ = nullptr;
    HICON hIconStarting_ = nullptr;
    HICON hIconStopping_ = nullptr;
    HICON hIconStopped_ = nullptr;
    TrayStatus lastTrayStatus_ = TrayStatus::Stopped;
    std::wstring lastTrayTooltip_;
    bool trayAdded_ = false;
    void InitTrayIcons();
    void CleanupTrayIcons();
    HICON GetTrayStatusIcon(TrayStatus status) const;
    void UpdateTrayIcon(bool force = false);

    static constexpr UINT ID_TIMER_CHECK = 101;

    // Menu item ID ranges
    static constexpr UINT ID_BASE_SERVICE = 1000;
    static constexpr UINT ID_START_ALL_BASE = 2000;
    static constexpr UINT ID_STOP_ALL_BASE  = 3000;
    static constexpr UINT ID_RELOAD = 9001;
    static constexpr UINT ID_OPEN_CONFIG = 9002;
    static constexpr UINT ID_EXIT = 9003;

    // Custom IPC message IDs
    static constexpr UINT WM_USER_IPC_START       = WM_USER + 100;
    static constexpr UINT WM_USER_IPC_STOP        = WM_USER + 101;
    static constexpr UINT WM_USER_IPC_RESTART     = WM_USER + 102;
    static constexpr UINT WM_USER_IPC_START_GROUP = WM_USER + 103;
    static constexpr UINT WM_USER_IPC_STOP_GROUP  = WM_USER + 104;

    struct TrackedMenuInfo {
        HMENU hMenu = nullptr;
        std::vector<int> serviceIndexByPos; // -1 if not a service
    };
    std::vector<TrackedMenuInfo> trackedMenus_;

    HHOOK hMsgHook_ = nullptr;
    static LRESULT CALLBACK MenuMsgFilterProc(int nCode, WPARAM wParam, LPARAM lParam);

    struct MenuEntry {
        enum Type { ServiceStart, ServiceStop, ServiceRestart, ServiceToggle, ServiceOpen, GroupStartAll, GroupStopAll };
        Type type;
        size_t serviceIndex = 0;
        std::string groupName;
    };
    std::map<UINT, MenuEntry> menuMap_;
};
