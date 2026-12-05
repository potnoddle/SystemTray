using System;
using System.Diagnostics;
using System.IO;

namespace ServiceTrayNet;

public enum LogLevel
{
    Debug,
    Info,
    Warn,
    Error
}

public sealed class Logger
{
    private const long MaxLogSize = 5 * 1024 * 1024; // 5 MB max
    private static readonly Lazy<Logger> _instance = new(() => new Logger());
    public static Logger Instance => _instance.Value;

    private readonly object _lock = new();
    private string _logPath = string.Empty;
    private LogLevel _minLevel = LogLevel.Info;
    private bool _initialized;

    private Logger() { }

    public void Init(string logPath, LogLevel minLevel = LogLevel.Info)
    {
        lock (_lock)
        {
            _logPath = logPath;
            _minLevel = minLevel;

            try
            {
                var dir = Path.GetDirectoryName(_logPath);
                if (!string.IsNullOrEmpty(dir))
                {
                    Directory.CreateDirectory(dir);
                }

                RotateIfNecessary();

                var banner = $"{Environment.NewLine}=== ServiceManager Logging Started [{DateTime.Now:yyyy-MM-dd HH:mm:ss.fff}] ==={Environment.NewLine}";
                File.AppendAllText(_logPath, banner);
                Trace.Write(banner);
                _initialized = true;
            }
            catch
            {
                try
                {
                    var fallbackDir = Path.Combine(
                        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                        "ServiceManager");
                    Directory.CreateDirectory(fallbackDir);
                    _logPath = Path.Combine(fallbackDir, "service_manager.log");
                    RotateIfNecessary();

                    var banner = $"{Environment.NewLine}=== ServiceManager Logging Started [{DateTime.Now:yyyy-MM-dd HH:mm:ss.fff}] ==={Environment.NewLine}";
                    File.AppendAllText(_logPath, banner);
                    Trace.Write(banner);
                    _initialized = true;
                }
                catch (Exception ex)
                {
                    Trace.WriteLine($"Logger init failed: {ex.Message}");
                }
            }
        }
    }

    public void SetMinLevel(LogLevel level)
    {
        lock (_lock)
        {
            _minLevel = level;
        }
    }

    public void Debug(string msg) => Log(LogLevel.Debug, msg);
    public void Info(string msg)  => Log(LogLevel.Info, msg);
    public void Warn(string msg)  => Log(LogLevel.Warn, msg);
    public void Error(string msg) => Log(LogLevel.Error, msg);

    public void Log(LogLevel level, string msg)
    {
        if (level < _minLevel) return;

        lock (_lock)
        {
            var levelStr = level switch
            {
                LogLevel.Debug => "DEBUG",
                LogLevel.Info  => "INFO ",
                LogLevel.Warn  => "WARN ",
                LogLevel.Error => "ERROR",
                _              => "INFO "
            };

            var line = $"[{DateTime.Now:yyyy-MM-dd HH:mm:ss.fff}] [{levelStr}] {msg}{Environment.NewLine}";
            Trace.Write(line);

            if (!_initialized || string.IsNullOrEmpty(_logPath)) return;

            try
            {
                RotateIfNecessary();
                File.AppendAllText(_logPath, line);
            }
            catch
            {
                // Avoid throwing inside logging
            }
        }
    }

    private void RotateIfNecessary()
    {
        if (string.IsNullOrEmpty(_logPath) || !File.Exists(_logPath)) return;

        var info = new FileInfo(_logPath);
        if (info.Length >= MaxLogSize)
        {
            var backupPath = _logPath + ".old";
            if (File.Exists(backupPath))
            {
                File.Delete(backupPath);
            }
            File.Move(_logPath, backupPath);
        }
    }
}
