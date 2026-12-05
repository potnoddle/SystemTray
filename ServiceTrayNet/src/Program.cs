using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Linq;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Threading;
using System.Windows.Forms;
using YamlDotNet.Serialization;
using YamlDotNet.Serialization.NamingConventions;

namespace ServiceTrayNet;

internal static class Program
{
    [STAThread]
    static int Main(string[] args)
    {
        var logPath = Path.Combine(AppContext.BaseDirectory, "service_manager.log");
        Logger.Instance.Init(logPath, LogLevel.Info);

        if (CliHandler.HandleCommandLine(args))
        {
            return 0;
        }

        using var mutex = new Mutex(true, "ServiceManager_SingleInstance", out bool createdNew);
        if (!createdNew)
        {
            Logger.Instance.Info("Another ServiceManager instance is already running. Exiting.");
            return 0;
        }

        Logger.Instance.Info("Launching ServiceTrayNet system-tray interface.");
        ApplicationConfiguration.Initialize();
        using var context = new TrayApplicationContext();
        Application.Run(context);
        Logger.Instance.Info("ServiceTrayNet system-tray interface terminated.");
        return 0;
    }
}

public sealed class TrayApplicationContext : ApplicationContext
{
    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool DestroyIcon(IntPtr hIcon);

    private static readonly Color ColorRunning  = Color.FromArgb(34, 197, 94);  // Vibrant Green
    private static readonly Color ColorChanging = Color.FromArgb(250, 204, 21); // Vibrant Yellow
    private static readonly Color ColorStopped  = Color.FromArgb(239, 68, 68);  // Vibrant Red

    private readonly NotifyIcon _trayIcon;
    private readonly Control _uiDispatcher;
    private readonly System.Windows.Forms.Timer _pollTimer;
    private readonly string _configPath;
    private readonly object _dataLock = new();

    private Config _config = new();
    private List<RuntimeServiceState> _states = new();
    private NamedPipeServer? _pipeServer;

    private Bitmap? _bmpRunning;
    private Bitmap? _bmpChanging;
    private Bitmap? _bmpStopped;

    private Icon? _baseIcon;
    private Icon? _iconRunning;
    private Icon? _iconChanging;
    private Icon? _iconStopped;
    private IntPtr _hIconRunning = IntPtr.Zero;
    private IntPtr _hIconChanging = IntPtr.Zero;
    private IntPtr _hIconStopped = IntPtr.Zero;

    private TrayStatus _lastTrayStatus = TrayStatus.Stopped;
    private string _lastTrayTooltip = string.Empty;

    public TrayApplicationContext()
    {
        _uiDispatcher = new Control();
        _uiDispatcher.CreateControl();

        var baseDir = AppContext.BaseDirectory;
        _configPath = Path.Combine(baseDir, "services.yaml");
        if (!File.Exists(_configPath))
        {
            _configPath = Path.Combine(baseDir, "config", "services.yaml");
        }

        LoadConfig();
        InitStatusBitmaps();
        InitTrayIcons();

        var contextMenu = new ContextMenuStrip();
        contextMenu.Opening += (_, _) =>
        {
            UpdateServiceStates();
            PopulateMenu(contextMenu);
        };

        _trayIcon = new NotifyIcon
        {
            Text = "Service Manager",
            Icon = _iconStopped ?? _baseIcon ?? SystemIcons.Application,
            Visible = true,
            ContextMenuStrip = contextMenu
        };

        _trayIcon.MouseUp += (_, e) =>
        {
            if (e.Button == MouseButtons.Left)
            {
                var mi = typeof(NotifyIcon).GetMethod("ShowContextMenu",
                    System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic);
                mi?.Invoke(_trayIcon, null);
            }
        };

        UpdateServiceStates();
        UpdateTrayIcon(force: true);
        PopulateMenu(contextMenu);

        _pollTimer = new System.Windows.Forms.Timer { Interval = 1500 };
        _pollTimer.Tick += (_, _) => UpdateServiceStates();
        _pollTimer.Start();

        _pipeServer = new NamedPipeServer(HandleIpcRequest);
        _pipeServer.Start();
    }

    private void InitStatusBitmaps()
    {
        _bmpRunning  ??= CreateCircleBitmap(ColorRunning, 16);
        _bmpChanging ??= CreateCircleBitmap(ColorChanging, 16);
        _bmpStopped  ??= CreateCircleBitmap(ColorStopped, 16);
    }

    private static Bitmap CreateCircleBitmap(Color color, int size = 16)
    {
        var bmp = new Bitmap(size, size, PixelFormat.Format32bppArgb);
        using var g = Graphics.FromImage(bmp);
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.Clear(Color.Transparent);

        float margin = 2.5f;
        float diameter = size - margin * 2.0f;
        using var brush = new SolidBrush(color);
        g.FillEllipse(brush, margin, margin, diameter, diameter);
        return bmp;
    }

    private Bitmap GetStateBitmap(ServiceState state) => state switch
    {
        ServiceState.Running  => _bmpRunning!,
        ServiceState.Starting => _bmpChanging!,
        ServiceState.Stopping => _bmpChanging!,
        _                     => _bmpStopped!
    };

    private void InitTrayIcons()
    {
        CleanupTrayIcons();

        try
        {
            var gearPath = Path.Combine(AppContext.BaseDirectory, "gear.ico");
            if (File.Exists(gearPath))
            {
                _baseIcon = new Icon(gearPath, 32, 32);
            }
            else
            {
                _baseIcon = Icon.ExtractAssociatedIcon(Application.ExecutablePath) ?? SystemIcons.Application;
            }
        }
        catch
        {
            _baseIcon = SystemIcons.Application;
        }

        (_iconRunning,  _hIconRunning)  = CreateStatusTrayIcon(_baseIcon, ColorRunning, 32);
        (_iconChanging, _hIconChanging) = CreateStatusTrayIcon(_baseIcon, ColorChanging, 32);
        (_iconStopped,  _hIconStopped)  = CreateStatusTrayIcon(_baseIcon, ColorStopped, 32);
    }

    private static (Icon icon, IntPtr handle) CreateStatusTrayIcon(Icon baseIcon, Color dotColor, int size = 32)
    {
        using var bmp = new Bitmap(size, size, PixelFormat.Format32bppArgb);
        using (var g = Graphics.FromImage(bmp))
        {
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.InterpolationMode = InterpolationMode.HighQualityBicubic;
            g.Clear(Color.Transparent);
            g.DrawIcon(baseIcon, new Rectangle(0, 0, size, size));

            // Bottom-right traffic-light badge geometry matching ServiceTrayCpp
            float cx = size * (22.5f / 32.0f);
            float cy = size * (22.5f / 32.0f);
            float rOuter = size * (9.0f / 32.0f);
            float rInner = size * (7.0f / 32.0f);

            using (var bezelBrush = new SolidBrush(Color.FromArgb(255, 18, 20, 26)))
            {
                g.FillEllipse(bezelBrush, cx - rOuter, cy - rOuter, rOuter * 2.0f, rOuter * 2.0f);
            }

            using (var dotBrush = new SolidBrush(dotColor))
            {
                g.FillEllipse(dotBrush, cx - rInner, cy - rInner, rInner * 2.0f, rInner * 2.0f);
            }

            // Subtle specular highlight
            float hlCx = cx - size * (2.3f / 32.0f);
            float hlCy = cy - size * (2.3f / 32.0f);
            float hlRadius = size * (2.2f / 32.0f);
            using var specBrush = new SolidBrush(Color.FromArgb(90, 255, 255, 255));
            g.FillEllipse(specBrush, hlCx - hlRadius * 0.5f, hlCy - hlRadius * 0.5f, hlRadius, hlRadius);
        }

        IntPtr hIcon = bmp.GetHicon();
        return (Icon.FromHandle(hIcon), hIcon);
    }

    private void CleanupTrayIcons()
    {
        _iconRunning?.Dispose();  _iconRunning = null;
        _iconChanging?.Dispose(); _iconChanging = null;
        _iconStopped?.Dispose();  _iconStopped = null;

        if (_hIconRunning  != IntPtr.Zero) { DestroyIcon(_hIconRunning);  _hIconRunning = IntPtr.Zero; }
        if (_hIconChanging != IntPtr.Zero) { DestroyIcon(_hIconChanging); _hIconChanging = IntPtr.Zero; }
        if (_hIconStopped  != IntPtr.Zero) { DestroyIcon(_hIconStopped);  _hIconStopped = IntPtr.Zero; }

        _baseIcon?.Dispose();
        _baseIcon = null;
    }

    private Icon GetTrayStatusIcon(TrayStatus status) => status switch
    {
        TrayStatus.Running  => _iconRunning  ?? _baseIcon ?? SystemIcons.Application,
        TrayStatus.Starting => _iconChanging ?? _baseIcon ?? SystemIcons.Application,
        TrayStatus.Stopping => _iconChanging ?? _baseIcon ?? SystemIcons.Application,
        _                   => _iconStopped  ?? _baseIcon ?? SystemIcons.Application
    };

    private void UpdateTrayIcon(bool force = false)
    {
        int total, running = 0, starting = 0, stopping = 0;
        lock (_dataLock)
        {
            total = _config.Services.Count;
            foreach (var st in _states)
            {
                if (st.State == ServiceState.Running)       running++;
                else if (st.State == ServiceState.Starting) starting++;
                else if (st.State == ServiceState.Stopping) stopping++;
            }
        }

        TrayStatus status;
        string tip;
        if (starting > 0)
        {
            status = TrayStatus.Starting;
            tip = $"Service Manager \u2014 Starting ({starting}) | {running}/{total} running";
        }
        else if (stopping > 0)
        {
            status = TrayStatus.Stopping;
            tip = $"Service Manager \u2014 Stopping ({stopping}) | {running}/{total} running";
        }
        else if (running > 0)
        {
            status = TrayStatus.Running;
            tip = $"Service Manager \u2014 {running}/{total} running";
        }
        else
        {
            status = TrayStatus.Stopped;
            tip = $"Service Manager \u2014 All stopped (0/{total})";
        }

        if (tip.Length > 127) tip = tip.Substring(0, 127);

        if (!force && status == _lastTrayStatus && tip == _lastTrayTooltip)
        {
            return;
        }

        _lastTrayStatus = status;
        _lastTrayTooltip = tip;
        _trayIcon.Icon = GetTrayStatusIcon(status);
        _trayIcon.Text = tip;
    }

    private void LoadConfig()
    {
        if (!File.Exists(_configPath))
        {
            var defaultPath = Path.Combine(Path.GetDirectoryName(_configPath) ?? AppContext.BaseDirectory, "services.default.yaml");
            if (File.Exists(defaultPath))
            {
                Directory.CreateDirectory(Path.GetDirectoryName(_configPath)!);
                File.Copy(defaultPath, _configPath);
            }
            else
            {
                CreateSampleConfig();
            }
        }

        try
        {
            var yaml = File.ReadAllText(_configPath);
            var deserializer = new DeserializerBuilder()
                .WithNamingConvention(UnderscoredNamingConvention.Instance)
                .IgnoreUnmatchedProperties()
                .Build();

            var parsed = deserializer.Deserialize<Config>(yaml) ?? new Config();
            parsed.Services ??= new();
            parsed.Groups ??= new();

            lock (_dataLock)
            {
                _config = parsed;
                _states = Enumerable.Range(0, _config.Services.Count)
                    .Select(_ => new RuntimeServiceState())
                    .ToList();
            }
        }
        catch (Exception ex)
        {
            Logger.Instance.Error($"Failed to load config '{_configPath}': {ex.Message}");
        }
    }

    private void ReloadConfig()
    {
        try
        {
            var yaml = File.ReadAllText(_configPath);
            var deserializer = new DeserializerBuilder()
                .WithNamingConvention(UnderscoredNamingConvention.Instance)
                .IgnoreUnmatchedProperties()
                .Build();

            var parsed = deserializer.Deserialize<Config>(yaml);
            if (parsed == null)
            {
                _trayIcon.ShowBalloonTip(3000, "Service Manager", "Reload failed: could not read services.yaml (keeping previous config).", ToolTipIcon.Warning);
                return;
            }

            parsed.Services ??= new();
            parsed.Groups ??= new();

            lock (_dataLock)
            {
                _config = parsed;
                _states = Enumerable.Range(0, _config.Services.Count)
                    .Select(_ => new RuntimeServiceState())
                    .ToList();
            }

            UpdateServiceStates();
            if (_trayIcon.ContextMenuStrip != null)
            {
                PopulateMenu(_trayIcon.ContextMenuStrip);
            }
            UpdateTrayIcon(force: true);
            _trayIcon.ShowBalloonTip(2000, "Service Manager", "Configuration reloaded.", ToolTipIcon.Info);
        }
        catch (Exception ex)
        {
            Logger.Instance.Error($"Reload failed: {ex.Message}");
            _trayIcon.ShowBalloonTip(3000, "Service Manager", $"Reload failed: {ex.Message}", ToolTipIcon.Error);
        }
    }

    private void CreateSampleConfig()
    {
        var sample = """
# Service Manager configuration
# Edit this file to add / remove services.
# Commands are executed via cmd.exe /c ...

services:
  - name: "Docker Desktop"
    start: 'net start "com.docker.service"'
    stop:  'net stop "com.docker.service"'
    group: "Infrastructure"

  - name: "Local Web Server (Port 8080)"
    start: 'powershell.exe -NoProfile -Command "Start-Process python -ArgumentList ''-m http.server 8080'' -WindowStyle Hidden"'
    stop:  'powershell.exe -NoProfile -Command "Get-Process -Name python -ErrorAction SilentlyContinue | Stop-Process -Force"'
    open:  'http://127.0.0.1:8080'
    group: "Web Applications"
    check_port: 8080
""";
        Directory.CreateDirectory(Path.GetDirectoryName(_configPath)!);
        File.WriteAllText(_configPath, sample);
    }

    private void PopulateMenu(ContextMenuStrip menu)
    {
        menu.Items.Clear();

        List<ServiceItem> servicesSnapshot;
        Dictionary<string, GroupInfo> groupsSnapshot;
        List<ServiceState> statesSnapshot;

        lock (_dataLock)
        {
            servicesSnapshot = _config.Services.ToList();
            groupsSnapshot = new Dictionary<string, GroupInfo>(_config.Groups);
            statesSnapshot = _states.Select(s => s.State).ToList();
        }

        var grouped = new SortedDictionary<string, List<int>>(StringComparer.Ordinal);
        var ungrouped = new List<int>();

        for (int i = 0; i < servicesSnapshot.Count; i++)
        {
            var grp = servicesSnapshot[i].Group;
            if (!string.IsNullOrWhiteSpace(grp))
            {
                if (!grouped.TryGetValue(grp, out var list))
                {
                    list = new List<int>();
                    grouped[grp] = list;
                }
                list.Add(i);
            }
            else
            {
                ungrouped.Add(i);
            }
        }

        // Ungrouped services first
        foreach (int idx in ungrouped)
        {
            var svc = servicesSnapshot[idx];
            var st = idx < statesSnapshot.Count ? statesSnapshot[idx] : ServiceState.Stopped;
            menu.Items.Add(BuildServiceMenuItem(idx, svc, st));
        }

        // Grouped services
        foreach (var kvp in grouped)
        {
            string gname = kvp.Key;
            var indices = kvp.Value;
            string title = groupsSnapshot.TryGetValue(gname, out var ginfo) && !string.IsNullOrWhiteSpace(ginfo.Description)
                ? ginfo.Description
                : gname;

            int runningCount = 0;
            int startingCount = 0;
            int stoppingCount = 0;
            foreach (int idx in indices)
            {
                var st = idx < statesSnapshot.Count ? statesSnapshot[idx] : ServiceState.Stopped;
                if (st == ServiceState.Running)  runningCount++;
                if (st == ServiceState.Starting) startingCount++;
                if (st == ServiceState.Stopping) stoppingCount++;
            }

            // First-level group dot rule:
            // - Yellow: any service changing state
            // - Green:  any service running (none changing)
            // - Red:    none running or changing
            Bitmap groupBmp = _bmpStopped!;
            if (startingCount > 0 || stoppingCount > 0)
            {
                groupBmp = _bmpChanging!;
            }
            else if (runningCount > 0)
            {
                groupBmp = _bmpRunning!;
            }

            var groupItem = new ToolStripMenuItem(title, groupBmp);

            // Individual services first
            foreach (int idx in indices)
            {
                var svc = servicesSnapshot[idx];
                var st = idx < statesSnapshot.Count ? statesSnapshot[idx] : ServiceState.Stopped;
                groupItem.DropDownItems.Add(BuildServiceMenuItem(idx, svc, st));
            }

            // Start all / Stop all below the services (matching ServiceTrayCpp)
            groupItem.DropDownItems.Add(new ToolStripSeparator());
            groupItem.DropDownItems.Add("Start all", null, (_, _) => StartGroup(gname));
            groupItem.DropDownItems.Add("Stop all", null, (_, _) => StopGroup(gname));

            menu.Items.Add(groupItem);
        }

        if (ungrouped.Count > 0 || grouped.Count > 0)
        {
            menu.Items.Add(new ToolStripSeparator());
        }

        menu.Items.Add("Reload config", null, (_, _) => ReloadConfig());
        menu.Items.Add("Open config folder", null, (_, _) => OpenConfigFolder());
        menu.Items.Add(new ToolStripSeparator());
        menu.Items.Add("Exit", null, (_, _) =>
        {
            _trayIcon.Visible = false;
            Application.Exit();
        });
    }

    private ToolStripMenuItem BuildServiceMenuItem(int idx, ServiceItem svc, ServiceState st)
    {
        var item = new ToolStripMenuItem(svc.Name, GetStateBitmap(st));

        var startItem = new ToolStripMenuItem("Start", null, (_, _) => StartServiceItem(idx));
        var stopItem = new ToolStripMenuItem("Stop", null, (_, _) => StopServiceItem(idx));
        var restartItem = new ToolStripMenuItem("Restart", null, (_, _) => RestartServiceItem(idx));

        if (st == ServiceState.Running)
        {
            startItem.Enabled = false;
        }
        else if (st == ServiceState.Starting)
        {
            startItem.Enabled = false;
            restartItem.Enabled = false;
        }
        else
        {
            stopItem.Enabled = false;
            restartItem.Enabled = false;
        }

        item.DropDownItems.Add(startItem);
        item.DropDownItems.Add(stopItem);
        item.DropDownItems.Add(restartItem);

        bool hasOpen = !string.IsNullOrWhiteSpace(svc.Open) || svc.CheckPort > 0;
        if (hasOpen)
        {
            string target = !string.IsNullOrWhiteSpace(svc.Open)
                ? svc.Open
                : $"http://127.0.0.1:{svc.CheckPort}";

            var openItem = new ToolStripMenuItem("Open Web UI", null, (_, _) => OpenUrlOrCommand(target, svc.Name));
            if (st == ServiceState.Stopping || st == ServiceState.Stopped)
            {
                openItem.Enabled = false;
            }
            item.DropDownItems.Add(openItem);
        }

        // Clicking the service row itself toggles Start/Stop
        item.Click += (_, _) => ToggleService(idx);
        return item;
    }

    private List<int> GetDependencyIndicesLocked(int index)
    {
        var deps = new List<int>();
        if (index < 0 || index >= _config.Services.Count) return deps;
        var s = _config.Services[index];

        void AddDep(int j)
        {
            if (j == index || deps.Contains(j)) return;
            deps.Add(j);
        }

        if (s.DependsOn != null)
        {
            foreach (var depName in s.DependsOn)
            {
                int found = _config.Services.FindIndex(x => x.Name == depName);
                if (found >= 0) AddDep(found);
            }
        }

        bool isSelfDocker = string.Equals(s.CheckProcess, "com.docker.backend.exe", StringComparison.OrdinalIgnoreCase) ||
                            s.Name == "Docker Desktop";
        if (s.RequiresDocker && !isSelfDocker)
        {
            int dockerIdx = _config.Services.FindIndex(d =>
                string.Equals(d.CheckProcess, "com.docker.backend.exe", StringComparison.OrdinalIgnoreCase) ||
                d.Name == "Docker Desktop");
            if (dockerIdx >= 0) AddDep(dockerIdx);
        }

        return deps;
    }

    private void StartServiceItem(int index)
    {
        var visited = new HashSet<int>();
        StartServiceItemInternal(index, visited);
        UpdateTrayIcon();
    }

    private void StartServiceItemInternal(int index, HashSet<int> visited)
    {
        if (!visited.Add(index)) return;

        ServiceItem? svcCopy;
        ServiceState curState = ServiceState.Stopped;
        List<int> deps;

        lock (_dataLock)
        {
            if (index < 0 || index >= _config.Services.Count) return;
            svcCopy = _config.Services[index];
            if (index < _states.Count) curState = _states[index].State;
            deps = GetDependencyIndicesLocked(index);
        }

        if (curState == ServiceState.Running || curState == ServiceState.Starting)
        {
            Logger.Instance.Info($"Skipping start for '{svcCopy.Name}': already {curState}");
            return;
        }

        if (curState == ServiceState.Stopped && CheckServiceRunning(svcCopy))
        {
            lock (_dataLock)
            {
                if (index < _states.Count)
                {
                    _states[index].State = ServiceState.Running;
                    _states[index].PendingStart = false;
                }
            }
            Logger.Instance.Info($"Skipping start for '{svcCopy.Name}': already running live");
            return;
        }

        foreach (int depIdx in deps)
        {
            StartServiceItemInternal(depIdx, visited);
        }

        bool waitForDeps = false;
        string cmd;
        string name;

        lock (_dataLock)
        {
            if (index < 0 || index >= _config.Services.Count || index >= _states.Count) return;
            var svc = _config.Services[index];
            cmd = svc.Start;
            name = svc.Name;

            foreach (int depIdx in deps)
            {
                if (depIdx < _states.Count && _states[depIdx].State != ServiceState.Running)
                {
                    waitForDeps = true;
                    break;
                }
            }

            _states[index].State = ServiceState.Starting;
            _states[index].TransitionStartTick = Environment.TickCount64;
            _states[index].PendingStart = waitForDeps;
            _states[index].PendingRestart = false;
            if (svc.AutoOpen)
            {
                _states[index].PendingAutoOpen = true;
            }
        }

        if (waitForDeps)
        {
            Logger.Instance.Info($"Queued start for '{name}': waiting for dependencies to become Running.");
        }
        else
        {
            RunCommand(cmd, name, "Start");
        }
    }

    private void StopServiceItem(int index) => StopServiceItemInternal(index, keepPendingRestart: false);

    private void StopServiceItemInternal(int index, bool keepPendingRestart)
    {
        string cmd;
        string name;

        lock (_dataLock)
        {
            if (index < 0 || index >= _config.Services.Count) return;
            var svc = _config.Services[index];
            cmd = svc.Stop;
            name = svc.Name;

            if (index < _states.Count)
            {
                _states[index].State = ServiceState.Stopping;
                _states[index].TransitionStartTick = Environment.TickCount64;
                _states[index].PendingAutoOpen = false;
                _states[index].PendingStart = false;
                if (!keepPendingRestart)
                {
                    _states[index].PendingRestart = false;
                }
            }
        }

        UpdateTrayIcon();
        RunCommand(cmd, name, "Stop");
    }

    private void RestartServiceItem(int index)
    {
        ServiceState st;
        string name;

        lock (_dataLock)
        {
            if (index < 0 || index >= _config.Services.Count || index >= _states.Count) return;
            st = _states[index].State;
            name = _config.Services[index].Name;

            if (st == ServiceState.Stopping)
            {
                _states[index].PendingRestart = true;
                Logger.Instance.Info($"Restart queued for '{name}' while stopping.");
                return;
            }
            if (st == ServiceState.Running || st == ServiceState.Starting)
            {
                _states[index].PendingRestart = true;
                _states[index].PendingStart = false;
            }
        }

        if (st == ServiceState.Running || st == ServiceState.Starting)
        {
            Logger.Instance.Info($"Restarting '{name}': stopping first.");
            StopServiceItemInternal(index, keepPendingRestart: true);
        }
        else
        {
            Logger.Instance.Info($"Restarting '{name}': currently stopped, starting directly.");
            StartServiceItem(index);
        }
    }

    private void ToggleService(int index)
    {
        ServiceState st;
        lock (_dataLock)
        {
            if (index < 0 || index >= _states.Count) return;
            st = _states[index].State;
        }

        if (st == ServiceState.Running || st == ServiceState.Starting)
        {
            StopServiceItem(index);
        }
        else
        {
            StartServiceItem(index);
        }
    }

    private void StartGroup(string groupName)
    {
        List<int> indices = new();
        lock (_dataLock)
        {
            for (int i = 0; i < _config.Services.Count; i++)
            {
                if (_config.Services[i].Group == groupName) indices.Add(i);
            }
        }
        foreach (int idx in indices) StartServiceItem(idx);
    }

    private void StopGroup(string groupName)
    {
        List<int> indices = new();
        lock (_dataLock)
        {
            for (int i = 0; i < _config.Services.Count; i++)
            {
                if (_config.Services[i].Group == groupName) indices.Add(i);
            }
        }
        foreach (int idx in indices) StopServiceItem(idx);
    }

    private void UpdateServiceStates()
    {
        List<ServiceItem> servicesCopy;
        lock (_dataLock)
        {
            servicesCopy = _config.Services.ToList();
            while (_states.Count < servicesCopy.Count) _states.Add(new RuntimeServiceState());
            if (_states.Count > servicesCopy.Count) _states.RemoveRange(servicesCopy.Count, _states.Count - servicesCopy.Count);
        }

        var runningResults = new bool[servicesCopy.Count];
        for (int i = 0; i < servicesCopy.Count; i++)
        {
            runningResults[i] = CheckServiceRunning(servicesCopy[i]);
        }

        long now = Environment.TickCount64;
        var toOpen = new List<(string target, string name)>();
        var toStart = new List<(string cmd, string name)>();
        var toRestart = new List<int>();

        lock (_dataLock)
        {
            if (_states.Count == servicesCopy.Count)
            {
                for (int i = 0; i < servicesCopy.Count; i++)
                {
                    var svc = servicesCopy[i];
                    bool isRunning = runningResults[i];
                    var cur = _states[i];

                    long startTimeoutMs = (svc.RequiresDocker ||
                                           string.Equals(svc.CheckProcess, "com.docker.backend.exe", StringComparison.OrdinalIgnoreCase) ||
                                           svc.Name == "Docker Desktop")
                        ? 90000
                        : 15000;

                    if (cur.State == ServiceState.Starting)
                    {
                        if (cur.PendingStart)
                        {
                            var deps = GetDependencyIndicesLocked(i);
                            bool allDepsRunning = true;
                            bool anyDepFailed = false;
                            foreach (int depIdx in deps)
                            {
                                if (depIdx < _states.Count && _states[depIdx].State != ServiceState.Running)
                                {
                                    allDepsRunning = false;
                                    if (_states[depIdx].State == ServiceState.Stopped)
                                    {
                                        anyDepFailed = true;
                                    }
                                }
                            }

                            if (allDepsRunning)
                            {
                                cur.PendingStart = false;
                                cur.TransitionStartTick = now;
                                toStart.Add((svc.Start, svc.Name));
                            }
                            else if (anyDepFailed || now - cur.TransitionStartTick > 120000)
                            {
                                cur.PendingStart = false;
                                cur.PendingAutoOpen = false;
                                cur.State = ServiceState.Stopped;
                                Logger.Instance.Warn($"Dependency startup failed or timed out for '{svc.Name}'");
                            }
                        }
                        else if (isRunning)
                        {
                            cur.State = ServiceState.Running;
                            if (cur.PendingAutoOpen)
                            {
                                cur.PendingAutoOpen = false;
                                string target = !string.IsNullOrWhiteSpace(svc.Open)
                                    ? svc.Open
                                    : (svc.CheckPort > 0 ? $"http://127.0.0.1:{svc.CheckPort}" : "");
                                if (!string.IsNullOrWhiteSpace(target))
                                {
                                    toOpen.Add((target, svc.Name));
                                }
                            }
                        }
                        else if (now - cur.TransitionStartTick > startTimeoutMs)
                        {
                            cur.State = ServiceState.Stopped;
                            cur.PendingAutoOpen = false;
                        }
                    }
                    else if (cur.State == ServiceState.Stopping)
                    {
                        if (!isRunning)
                        {
                            cur.State = ServiceState.Stopped;
                            cur.PendingAutoOpen = false;
                            if (cur.PendingRestart)
                            {
                                cur.PendingRestart = false;
                                toRestart.Add(i);
                            }
                        }
                        else if (now - cur.TransitionStartTick > 15000)
                        {
                            cur.State = ServiceState.Running;
                            cur.PendingRestart = false;
                        }
                    }
                    else
                    {
                        cur.State = isRunning ? ServiceState.Running : ServiceState.Stopped;
                        if (!isRunning)
                        {
                            cur.PendingAutoOpen = false;
                        }
                    }
                }
            }
        }

        foreach (var (cmd, name) in toStart)
        {
            RunCommand(cmd, name, "Start");
        }
        foreach (int idx in toRestart)
        {
            StartServiceItem(idx);
        }
        foreach (var (target, name) in toOpen)
        {
            OpenUrlOrCommand(target, name);
        }

        UpdateTrayIcon();
    }

    private static bool CheckServiceRunning(ServiceItem svc)
    {
        if (svc.CheckPort > 0)
        {
            try
            {
                using var client = new TcpClient();
                var connectTask = client.ConnectAsync("127.0.0.1", svc.CheckPort);
                if (connectTask.Wait(80) && client.Connected)
                {
                    return true;
                }
            }
            catch
            {
                // Port not reachable
            }
            return false;
        }

        if (!string.IsNullOrWhiteSpace(svc.CheckProcess))
        {
            try
            {
                var procName = Path.GetFileNameWithoutExtension(svc.CheckProcess);
                var procs = Process.GetProcessesByName(procName);
                bool found = procs.Length > 0;
                foreach (var p in procs) p.Dispose();
                return found;
            }
            catch
            {
                return false;
            }
        }

        return false;
    }

    private void RunCommand(string command, string name, string action)
    {
        if (string.IsNullOrWhiteSpace(command)) return;
        Logger.Instance.Info($"Executing command [{action} {name}]: {command}");

        try
        {
            var psi = new ProcessStartInfo
            {
                FileName = "cmd.exe",
                Arguments = $"/c {command}",
                UseShellExecute = false,
                CreateNoWindow = true,
                WorkingDirectory = AppContext.BaseDirectory
            };

            using var proc = Process.Start(psi);
            if (proc == null)
            {
                Logger.Instance.Error($"Failed to start process for {name}");
                _trayIcon.ShowBalloonTip(3000, "Failed to run command", $"{action} {name}", ToolTipIcon.Warning);
            }
            else
            {
                Logger.Instance.Info($"Process successfully launched for {name}");
            }
        }
        catch (Exception ex)
        {
            Logger.Instance.Error($"Failed to create process for {name}: {ex.Message}");
            _trayIcon.ShowBalloonTip(3000, "Failed to run command", $"{action} {name}", ToolTipIcon.Warning);
        }
    }

    private void OpenUrlOrCommand(string target, string name)
    {
        if (string.IsNullOrWhiteSpace(target)) return;

        if (target.StartsWith("http://", StringComparison.OrdinalIgnoreCase) ||
            target.StartsWith("https://", StringComparison.OrdinalIgnoreCase))
        {
            try
            {
                Process.Start(new ProcessStartInfo(target) { UseShellExecute = true });
            }
            catch (Exception ex)
            {
                Logger.Instance.Error($"Failed to open Web UI for '{name}': {ex.Message}");
                _trayIcon.ShowBalloonTip(3000, "Failed to open Web UI", name, ToolTipIcon.Warning);
            }
        }
        else
        {
            Logger.Instance.Warn($"Blocked non-HTTP open target for '{name}': {target}");
            _trayIcon.ShowBalloonTip(3000, "Blocked unsafe open target", name, ToolTipIcon.Warning);
        }
    }

    private void OpenConfigFolder()
    {
        var dir = Path.GetDirectoryName(_configPath) ?? AppContext.BaseDirectory;
        try
        {
            Process.Start(new ProcessStartInfo("explorer.exe", dir) { UseShellExecute = true });
        }
        catch (Exception ex)
        {
            Logger.Instance.Error($"Failed to open config folder: {ex.Message}");
        }
    }

    private string HandleIpcRequest(string reqJson)
    {
        try
        {
            using var doc = JsonDocument.Parse(reqJson);
            var root = doc.RootElement;
            string action = root.TryGetProperty("action", out var aProp) ? aProp.GetString() ?? "" : "";
            Logger.Instance.Info($"IPC Action received: {action}");

            string TrafficLightString(TrayStatus ts) => ts switch
            {
                TrayStatus.Running  => "green",
                TrayStatus.Starting => "yellow",
                TrayStatus.Stopping => "yellow",
                _                   => "red"
            };

            if (action == IpcProtocol.CmdList)
            {
                string filterGroup = root.TryGetProperty("group", out var gProp) ? gProp.GetString() ?? "" : "";
                lock (_dataLock)
                {
                    var items = _config.Services
                        .Select((s, i) => (s, i))
                        .Where(x => string.IsNullOrEmpty(filterGroup) || x.s.Group == filterGroup)
                        .Select(x =>
                        {
                            var st = x.i < _states.Count ? _states[x.i].State : ServiceState.Stopped;
                            return new
                            {
                                name = x.s.Name,
                                group = x.s.Group,
                                state = st.ToString(),
                                port = x.s.CheckPort,
                                process = x.s.CheckProcess,
                                open = x.s.Open
                            };
                        });

                    return JsonSerializer.Serialize(new
                    {
                        status = "ok",
                        traffic_light = TrafficLightString(_lastTrayStatus),
                        services = items
                    });
                }
            }
            else if (action == IpcProtocol.CmdGetService)
            {
                string target = root.TryGetProperty("service", out var sProp) ? sProp.GetString() ?? "" : "";
                lock (_dataLock)
                {
                    int idx = _config.Services.FindIndex(s => s.Name == target);
                    if (idx < 0)
                    {
                        Logger.Instance.Warn($"IPC get_service requested for unknown service: {target}");
                        return JsonSerializer.Serialize(new { status = "error", error = $"Service not found: {target}" });
                    }

                    var s = _config.Services[idx];
                    var st = idx < _states.Count ? _states[idx].State : ServiceState.Stopped;
                    return JsonSerializer.Serialize(new
                    {
                        status = "ok",
                        service = new
                        {
                            name = s.Name,
                            group = s.Group,
                            state = st.ToString(),
                            port = s.CheckPort,
                            process = s.CheckProcess,
                            open = s.Open
                        }
                    });
                }
            }
            else if (action == IpcProtocol.CmdStatus)
            {
                lock (_dataLock)
                {
                    int running = 0, starting = 0, stopping = 0, stopped = 0;
                    foreach (var st in _states)
                    {
                        if (st.State == ServiceState.Running) running++;
                        else if (st.State == ServiceState.Starting) starting++;
                        else if (st.State == ServiceState.Stopping) stopping++;
                        else stopped++;
                    }

                    return JsonSerializer.Serialize(new
                    {
                        status = "ok",
                        traffic_light = TrafficLightString(_lastTrayStatus),
                        total = _config.Services.Count,
                        running,
                        starting,
                        stopping,
                        stopped
                    });
                }
            }
            else if (action == IpcProtocol.CmdStart || action == IpcProtocol.CmdStop || action == IpcProtocol.CmdRestart)
            {
                string target = root.TryGetProperty("service", out var sProp) ? sProp.GetString() ?? "" : "";
                int foundIdx = -1;
                ServiceState curSt = ServiceState.Stopped;
                lock (_dataLock)
                {
                    foundIdx = _config.Services.FindIndex(s => s.Name == target);
                    if (foundIdx >= 0 && foundIdx < _states.Count)
                    {
                        curSt = _states[foundIdx].State;
                    }
                }

                if (foundIdx < 0)
                {
                    Logger.Instance.Warn($"IPC {action} requested for unknown service: {target}");
                    return JsonSerializer.Serialize(new { status = "error", error = $"Service not found: {target}" });
                }

                if (action == IpcProtocol.CmdStart)
                {
                    if (curSt == ServiceState.Running)
                    {
                        return JsonSerializer.Serialize(new { status = "ok", message = $"{target} is already running (use restart to stop and start it)" });
                    }
                    if (curSt == ServiceState.Starting)
                    {
                        return JsonSerializer.Serialize(new { status = "ok", message = $"{target} is already starting" });
                    }
                }

                _uiDispatcher.BeginInvoke(() =>
                {
                    if (action == IpcProtocol.CmdStart) StartServiceItem(foundIdx);
                    else if (action == IpcProtocol.CmdStop) StopServiceItem(foundIdx);
                    else RestartServiceItem(foundIdx);
                });

                string verb = action == IpcProtocol.CmdStart ? "Start" : action == IpcProtocol.CmdStop ? "Stop" : "Restart";
                return JsonSerializer.Serialize(new { status = "ok", message = $"{verb} initiated for {target}" });
            }
            else if (action == IpcProtocol.CmdStartGroup || action == IpcProtocol.CmdStopGroup)
            {
                string group = root.TryGetProperty("group", out var gProp) ? gProp.GetString() ?? "" : "";
                Logger.Instance.Info($"IPC {action} requested for: {group}");

                _uiDispatcher.BeginInvoke(() =>
                {
                    if (action == IpcProtocol.CmdStartGroup) StartGroup(group);
                    else StopGroup(group);
                });

                string verb = action == IpcProtocol.CmdStartGroup ? "Start" : "Stop";
                return JsonSerializer.Serialize(new { status = "ok", message = $"{verb} group initiated for {group}" });
            }
            else if (action == IpcProtocol.CmdReload)
            {
                Logger.Instance.Info("IPC reload requested");
                _uiDispatcher.BeginInvoke(ReloadConfig);
                return "{\"status\":\"ok\",\"message\":\"Configuration reload requested\"}";
            }

            Logger.Instance.Warn($"IPC Unknown action received: {action}");
            return JsonSerializer.Serialize(new { status = "error", error = $"Unknown action: {action}" });
        }
        catch (Exception ex)
        {
            Logger.Instance.Error($"IPC request error: {ex.Message}");
            return JsonSerializer.Serialize(new { status = "error", error = ex.Message });
        }
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing)
        {
            _pollTimer.Stop();
            _pollTimer.Dispose();

            _pipeServer?.Dispose();
            _pipeServer = null;

            _trayIcon.Visible = false;
            _trayIcon.Dispose();

            _bmpRunning?.Dispose();
            _bmpChanging?.Dispose();
            _bmpStopped?.Dispose();

            CleanupTrayIcons();
            _uiDispatcher.Dispose();
        }
        base.Dispose(disposing);
    }
}
