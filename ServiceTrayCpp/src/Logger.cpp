#include "Logger.h"
#include <chrono>
#include <iomanip>
#include <sstream>

void Logger::Init(const std::filesystem::path& logPath, LogLevel minLevel) {
    std::lock_guard<std::mutex> lock(mutex_);
    logPath_ = logPath;
    minLevel_ = minLevel;

    std::error_code ec;
    std::filesystem::create_directories(logPath_.parent_path(), ec);

    RotateIfNecessary();

    fileStream_.open(logPath_, std::ios::app);
    if (!fileStream_.is_open()) {
        wchar_t localAppData[MAX_PATH]{};
        if (GetEnvironmentVariableW(L"LOCALAPPDATA", localAppData, MAX_PATH) > 0) {
            std::filesystem::path fallbackPath = std::filesystem::path(localAppData) / "ServiceManager" / "service_manager.log";
            std::filesystem::create_directories(fallbackPath.parent_path(), ec);
            logPath_ = fallbackPath;
            RotateIfNecessary();
            fileStream_.open(logPath_, std::ios::app);
        }
    }

    if (fileStream_.is_open()) {
        std::string banner = "\n=== ServiceManager Logging Started [" + CurrentTimestamp() + "] ===\n";
        fileStream_ << banner << std::flush;
        OutputDebugStringA(banner.c_str());
    }
}

Logger::~Logger() {
    std::lock_guard<std::mutex> lock(mutex_);
    if (fileStream_.is_open()) {
        fileStream_.close();
    }
}

std::string Logger::LevelToString(LogLevel level) const {
    switch (level) {
        case LogLevel::Debug: return "DEBUG";
        case LogLevel::Info:  return "INFO ";
        case LogLevel::Warn:  return "WARN ";
        case LogLevel::Error: return "ERROR";
        default:              return "INFO ";
    }
}

std::string Logger::CurrentTimestamp() const {
    auto now = std::chrono::system_clock::now();
    auto timer = std::chrono::system_clock::to_time_t(now);
    auto ms = std::chrono::duration_cast<std::chrono::milliseconds>(now.time_since_epoch()) % 1000;

    std::tm bt{};
    localtime_s(&bt, &timer);

    std::ostringstream ss;
    ss << std::put_time(&bt, "%Y-%m-%d %H:%M:%S")
       << '.' << std::setfill('0') << std::setw(3) << ms.count();
    return ss.str();
}

void Logger::RotateIfNecessary() {
    if (logPath_.empty()) return;

    std::error_code ec;
    if (std::filesystem::exists(logPath_, ec)) {
        auto size = std::filesystem::file_size(logPath_, ec);
        if (!ec && size >= MAX_LOG_SIZE) {
            if (fileStream_.is_open()) {
                fileStream_.close();
            }
            auto backupPath = logPath_;
            backupPath += ".old";
            std::filesystem::remove(backupPath, ec);
            std::filesystem::rename(logPath_, backupPath, ec);
        }
    }
}

void Logger::Log(LogLevel level, const std::string& msg) {
    if (level < minLevel_) return;

    std::lock_guard<std::mutex> lock(mutex_);
    std::string line = "[" + CurrentTimestamp() + "] [" + LevelToString(level) + "] " + msg + "\n";

    OutputDebugStringA(line.c_str());

    if (fileStream_.is_open()) {
        fileStream_ << line << std::flush;
    }
}

void Logger::Log(LogLevel level, const std::wstring& msg) {
    if (level < minLevel_) return;
    int len = WideCharToMultiByte(CP_UTF8, 0, msg.c_str(), -1, nullptr, 0, nullptr, nullptr);
    if (len > 0) {
        std::string utf8(len - 1, '\0');
        WideCharToMultiByte(CP_UTF8, 0, msg.c_str(), -1, utf8.data(), len, nullptr, nullptr);
        Log(level, utf8);
    }
}
