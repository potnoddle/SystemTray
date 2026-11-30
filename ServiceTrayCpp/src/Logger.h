#pragma once

#include <string>
#include <mutex>
#include <fstream>
#include <filesystem>
#include <windows.h>

enum class LogLevel {
    Debug,
    Info,
    Warn,
    Error
};

class Logger {
public:
    static Logger& Instance() {
        static Logger instance;
        return instance;
    }

    void Init(const std::filesystem::path& logPath, LogLevel minLevel = LogLevel::Info);
    void Log(LogLevel level, const std::string& msg);
    void Log(LogLevel level, const std::wstring& msg);

    void SetMinLevel(LogLevel level) { minLevel_ = level; }

private:
    Logger() = default;
    ~Logger();

    std::string LevelToString(LogLevel level) const;
    std::string CurrentTimestamp() const;
    void RotateIfNecessary();

    std::mutex mutex_;
    std::filesystem::path logPath_;
    std::ofstream fileStream_;
    LogLevel minLevel_ = LogLevel::Info;
    static constexpr uintmax_t MAX_LOG_SIZE = 5 * 1024 * 1024; // 5 MB max
};

#define LOG_DEBUG(msg) Logger::Instance().Log(LogLevel::Debug, (msg))
#define LOG_INFO(msg)  Logger::Instance().Log(LogLevel::Info,  (msg))
#define LOG_WARN(msg)  Logger::Instance().Log(LogLevel::Warn,  (msg))
#define LOG_ERROR(msg) Logger::Instance().Log(LogLevel::Error, (msg))
