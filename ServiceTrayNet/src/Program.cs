using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Windows.Forms;
using YamlDotNet.Serialization;
using YamlDotNet.Serialization.NamingConventions;

namespace ServiceTrayNet;

internal static class Program
{
    [STAThread]
    static void Main()
    {
        ApplicationConfiguration.Initialize();
        Application.Run(new TrayApplicationContext());
    }
}

public class TrayApplicationContext : ApplicationContext
{
    private readonly NotifyIcon _trayIcon;
    private Config _config = new();
    private readonly string _configPath;

    public TrayApplicationContext()
    {
        // Look for config next to the executable, then in a "config" subfolder
        var baseDir = AppContext.BaseDirectory;
        _configPath = Path.Combine(baseDir, "services.yaml");
        if (!File.Exists(_configPath))
            _configPath = Path.Combine(baseDir, "config", "services.yaml");

        LoadConfig();

        _trayIcon = new NotifyIcon
        {
            Text = "ServiceTrayNet",
            Icon = LoadIcon(),
            Visible = true,
            ContextMenuStrip = BuildMenu()
        };

        _trayIcon.DoubleClick += (_, _) =>
        {
            // Optional: show a simple status or just ignore
        };
    }

    private Icon LoadIcon()
    {
        try
        {
            var icoPath = Path.Combine(AppContext.BaseDirectory, "app.ico");
            if (File.Exists(icoPath))
                return new Icon(icoPath);
        }
        catch { /* fall through */ }

        // Fallback: simple system icon
        return SystemIcons.Application;
    }

    private void LoadConfig()
    {
        if (!File.Exists(_configPath))
        {
            MessageBox.Show(
                $"Config file not found:\n{_configPath}\n\nA sample will be created.",
                "ServiceTrayNet",
                MessageBoxButtons.OK,
                MessageBoxIcon.Warning);

            CreateSampleConfig();
        }

        try
        {
            var yaml = File.ReadAllText(_configPath);
            var deserializer = new DeserializerBuilder()
                .WithNamingConvention(CamelCaseNamingConvention.Instance)
                .IgnoreUnmatchedProperties()
                .Build();

            _config = deserializer.Deserialize<Config>(yaml) ?? new Config();
        }
        catch (Exception ex)
        {
            MessageBox.Show(
                $"Failed to load config:\n{ex.Message}",
                "ServiceTrayNet",
                MessageBoxButtons.OK,
                MessageBoxIcon.Error);
            _config = new Config();
        }
    }

    private void CreateSampleConfig()
    {
        var sample = """
# ServiceTrayNet configuration
# Add or remove services freely. Commands can be anything that works in cmd.exe.

services:
  - name: "Docker Desktop"
    start: 'net start "com.docker.service"'
    stop:  'net stop "com.docker.service"'
    group: "Infrastructure"

  - name: "Llama 8B"
    start: 'C:\\path\\to\\start-llama-8b.cmd'
    stop:  'C:\\path\\to\\stop-llama-8b.cmd'
    group: "Llama"

  - name: "Llama 70B"
    start: 'C:\\path\\to\\start-llama-70b.cmd'
    stop:  'C:\\path\\to\\stop-llama-70b.cmd'
    group: "Llama"

  - name: "My Compose Stack"
    start: 'docker compose -f C:\\projects\\stack\\docker-compose.yml up -d'
    stop:  'docker compose -f C:\\projects\\stack\\docker-compose.yml down'
    group: "Infrastructure"

groups:
  Llama:
    description: "All Llama instances"
  Infrastructure:
    description: "Docker & system services"
""";
        Directory.CreateDirectory(Path.GetDirectoryName(_configPath)!);
        File.WriteAllText(_configPath, sample);
    }

    private ContextMenuStrip BuildMenu()
    {
        var menu = new ContextMenuStrip();

        var services = _config.Services ?? new();
        var groups = _config.Groups ?? new();

        // Group services
        var grouped = services
            .Where(s => !string.IsNullOrWhiteSpace(s.Group))
            .GroupBy(s => s.Group!)
            .ToDictionary(g => g.Key, g => g.ToList());

        var ungrouped = services
            .Where(s => string.IsNullOrWhiteSpace(s.Group))
            .ToList();

        // Ungrouped services first
        foreach (var svc in ungrouped)
        {
            var item = new ToolStripMenuItem(svc.Name ?? "Unnamed");
            item.DropDownItems.Add("Start", null, (_, _) => RunCommand(svc.Start, svc.Name, "Start"));
            item.DropDownItems.Add("Stop", null, (_, _) => RunCommand(svc.Stop, svc.Name, "Stop"));

            var openTarget = !string.IsNullOrWhiteSpace(svc.Open)
                ? svc.Open
                : (svc.CheckPort > 0 ? $"http://127.0.0.1:{svc.CheckPort}" : null);
            if (!string.IsNullOrWhiteSpace(openTarget))
            {
                item.DropDownItems.Add("Open Web UI", null, (_, _) => OpenUrl(openTarget, svc.Name));
            }

            // Clicking the service item directly toggles/starts the service
            item.Click += (_, _) => RunCommand(svc.Start, svc.Name, "Start");

            menu.Items.Add(item);
        }

        // Groups
        foreach (var g in grouped)
        {
            var groupName = g.Key;
            var desc = groups.TryGetValue(groupName, out var ginfo) && !string.IsNullOrWhiteSpace(ginfo.Description)
                ? ginfo.Description
                : groupName;

            var groupItem = new ToolStripMenuItem(desc);

            // Start all / Stop all
            groupItem.DropDownItems.Add($"▶ Start all ({groupName})", null, (_, _) =>
            {
                foreach (var s in g.Value)
                    RunCommand(s.Start, s.Name, "Start");
            });
            groupItem.DropDownItems.Add($"■ Stop all ({groupName})", null, (_, _) =>
            {
                foreach (var s in g.Value)
                    RunCommand(s.Stop, s.Name, "Stop");
            });
            groupItem.DropDownItems.Add(new ToolStripSeparator());

            // Individual services inside the group
            foreach (var svc in g.Value)
            {
                var item = new ToolStripMenuItem(svc.Name ?? "Unnamed");
                item.DropDownItems.Add("Start", null, (_, _) => RunCommand(svc.Start, svc.Name, "Start"));
                item.DropDownItems.Add("Stop", null, (_, _) => RunCommand(svc.Stop, svc.Name, "Stop"));

                var openTarget = !string.IsNullOrWhiteSpace(svc.Open)
                    ? svc.Open
                    : (svc.CheckPort > 0 ? $"http://127.0.0.1:{svc.CheckPort}" : null);
                if (!string.IsNullOrWhiteSpace(openTarget))
                {
                    item.DropDownItems.Add("Open Web UI", null, (_, _) => OpenUrl(openTarget, svc.Name));
                }

                // Clicking the service item directly toggles/starts the service
                item.Click += (_, _) => RunCommand(svc.Start, svc.Name, "Start");

                groupItem.DropDownItems.Add(item);
            }

            menu.Items.Add(groupItem);
        }

        menu.Items.Add(new ToolStripSeparator());
        menu.Items.Add("Reload config", null, (_, _) =>
        {
            LoadConfig();
            _trayIcon.ContextMenuStrip = BuildMenu();
            _trayIcon.ShowBalloonTip(2000, "ServiceTrayNet", "Configuration reloaded.", ToolTipIcon.Info);
        });
        menu.Items.Add("Open config folder", null, (_, _) =>
        {
            var dir = Path.GetDirectoryName(_configPath)!;
            Process.Start(new ProcessStartInfo("explorer.exe", dir) { UseShellExecute = true });
        });
        menu.Items.Add(new ToolStripSeparator());
        menu.Items.Add("Exit", null, (_, _) =>
        {
            _trayIcon.Visible = false;
            Application.Exit();
        });

        return menu;
    }

    private void RunCommand(string? command, string? name, string action)
    {
        if (string.IsNullOrWhiteSpace(command))
        {
            _trayIcon.ShowBalloonTip(3000, "ServiceTrayNet",
                $"No {action.ToLower()} command defined for '{name}'.", ToolTipIcon.Warning);
            return;
        }

        try
        {
            var psi = new ProcessStartInfo
            {
                FileName = "cmd.exe",
                Arguments = $"/c {command}",
                UseShellExecute = false,
                CreateNoWindow = true,
                RedirectStandardOutput = true,
                RedirectStandardError = true,
                WorkingDirectory = AppContext.BaseDirectory
            };

            using var proc = Process.Start(psi);
            if (proc == null)
            {
                _trayIcon.ShowBalloonTip(3000, "ServiceTrayNet",
                    $"Failed to start process for '{name}'.", ToolTipIcon.Error);
                return;
            }

            // Fire-and-forget for most cases; we don't block the UI
            proc.EnableRaisingEvents = true;
            proc.Exited += (_, _) =>
            {
                var success = proc.ExitCode == 0;
            };
        }
        catch (Exception ex)
        {
            _trayIcon.ShowBalloonTip(4000, "ServiceTrayNet",
                $"Error {action.ToLower()}ing '{name}':\n{ex.Message}", ToolTipIcon.Error);
        }
    }

    private void OpenUrl(string? url, string? name)
    {
        if (string.IsNullOrWhiteSpace(url)) return;

        try
        {
            Process.Start(new ProcessStartInfo(url) { UseShellExecute = true });
        }
        catch (Exception ex)
        {
            _trayIcon.ShowBalloonTip(4000, "ServiceTrayNet",
                $"Error opening '{name}':\n{ex.Message}", ToolTipIcon.Error);
        }
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing)
        {
            _trayIcon.Visible = false;
            _trayIcon.Dispose();
        }
        base.Dispose(disposing);
    }
}

// ── Config models ──────────────────────────────────────────────

public class Config
{
    public List<ServiceItem> Services { get; set; } = new();
    public Dictionary<string, GroupInfo> Groups { get; set; } = new();
}

public class ServiceItem
{
    public string? Name { get; set; }
    public string? Start { get; set; }
    public string? Stop { get; set; }
    public string? Open { get; set; }
    public string? Group { get; set; }
    public int CheckPort { get; set; }
}

public class GroupInfo
{
    public string? Description { get; set; }
}
