#pragma once

#include <string>
#include <vector>
#include <map>
#include <optional>

struct ServiceItem {
    std::string name;
    std::string start;
    std::string stop;
    std::string open;    // optional URL or command to open web UI / dashboard
    bool autoOpen = false; // automatically open in browser when service transitions to running
    bool requiresDocker = false; // true if service container requires Docker Desktop to be running
    std::string group;   // empty = ungrouped
    int checkPort = 0;   // 0 = none
    std::string checkProcess; // e.g. "llama-server.exe" or "hermes.exe"
    std::vector<std::string> dependsOn; // optional list of service names this service depends on
};

struct GroupInfo {
    std::string description;
};

struct Config {
    std::vector<ServiceItem> services;
    std::map<std::string, GroupInfo> groups;
};

// Load config from YAML-like file.
// Returns empty optional on failure.
std::optional<Config> LoadConfig(const std::wstring& path);

// Create a sample config file if it does not exist.
bool CreateSampleConfig(const std::wstring& path);
