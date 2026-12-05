#include "Config.h"
#include <windows.h>
#include <fstream>
#include <sstream>
#include <algorithm>
#include <cctype>
#include <filesystem>

namespace {

std::string Trim(const std::string& s) {
    auto start = s.find_first_not_of(" \t\r\n");
    if (start == std::string::npos) return {};
    auto end = s.find_last_not_of(" \t\r\n");
    return s.substr(start, end - start + 1);
}

std::string Unquote(std::string val) {
    if (val.size() >= 2 &&
        ((val.front() == '"' && val.back() == '"') ||
         (val.front() == '\'' && val.back() == '\''))) {
        val = val.substr(1, val.size() - 2);
    }
    return val;
}

bool ParseBool(const std::string& val) {
    return val == "true" || val == "1" || val == "yes";
}

void ParseDependsOnInline(ServiceItem& item, const std::string& rawVal) {
    std::string v = Trim(rawVal);
    if (v.empty()) return;
    if (v.front() == '[' && v.back() == ']') {
        std::string inner = v.substr(1, v.size() - 2);
        std::istringstream ss(inner);
        std::string tok;
        while (std::getline(ss, tok, ',')) {
            std::string name = Unquote(Trim(tok));
            if (!name.empty()) item.dependsOn.push_back(name);
        }
    } else {
        std::string name = Unquote(v);
        if (!name.empty()) item.dependsOn.push_back(name);
    }
}

void ApplyServiceProperty(ServiceItem& item, const std::string& key, const std::string& val) {
    if (key == "name") item.name = val;
    else if (key == "start") item.start = val;
    else if (key == "stop") item.stop = val;
    else if (key == "open" || key == "url") item.open = val;
    else if (key == "auto_open" || key == "autoopen") item.autoOpen = ParseBool(val);
    else if (key == "requires_docker" || key == "requiresdocker") item.requiresDocker = ParseBool(val);
    else if (key == "group") item.group = val;
    else if (key == "check_port" || key == "port") item.checkPort = std::atoi(val.c_str());
    else if (key == "check_process" || key == "process") item.checkProcess = val;
    else if (key == "depends_on" || key == "dependson") ParseDependsOnInline(item, val);
}

// Very small YAML subset parser tailored to our schema.
// Supports the structure used in services.yaml.
// Not a general-purpose YAML parser.
std::optional<Config> ParseSimpleYaml(const std::string& content) {
    Config cfg;
    std::istringstream in(content);
    std::string line;

    enum class Section { None, Services, Groups };
    Section section = Section::None;

    ServiceItem current;
    bool inService = false;
    bool inDependsOn = false;
    std::string currentGroupKey;

    auto flushService = [&]() {
        if (inService && !current.name.empty()) {
            cfg.services.push_back(current);
        }
        current = {};
        inService = false;
        inDependsOn = false;
    };

    while (std::getline(in, line)) {
        // Remove comments (a '#' inside quotes is part of the value)
        {
            char q = 0;
            for (size_t i = 0; i < line.size(); ++i) {
                char c = line[i];
                if (q) { if (c == q) q = 0; }
                else if (c == '"' || c == '\'') q = c;
                else if (c == '#' && (i == 0 || line[i - 1] == ' ' || line[i - 1] == '\t')) {
                    line.resize(i);
                    break;
                }
            }
        }
        // Strip UTF-8 BOM
        if (line.compare(0, 3, "\xEF\xBB\xBF") == 0) line.erase(0, 3);

        line = Trim(line);
        if (line.empty()) continue;

        if (line == "services:") {
            flushService();
            section = Section::Services;
            continue;
        }
        if (line == "groups:") {
            flushService();
            section = Section::Groups;
            continue;
        }

        if (section == Section::Services) {
            // New list item or depends_on item
            if (line.rfind("- ", 0) == 0 || line == "-") {
                std::string rest = (line.size() > 2) ? Trim(line.substr(1)) : "";
                bool isDependsOnItem = false;
                if (inService && inDependsOn && !rest.empty()) {
                    if (rest.front() == '"' || rest.front() == '\'' || rest.find(':') == std::string::npos) {
                        isDependsOnItem = true;
                    }
                }
                if (isDependsOnItem) {
                    std::string dep = Unquote(rest);
                    if (!dep.empty()) current.dependsOn.push_back(dep);
                    continue;
                }

                flushService();
                inService = true;
                // handle inline "- name: value" form
                if (!rest.empty()) {
                    auto colon = rest.find(':');
                    if (colon != std::string::npos) {
                        auto key = Trim(rest.substr(0, colon));
                        auto rawVal = Trim(rest.substr(colon + 1));
                        inDependsOn = (key == "depends_on" || key == "dependson") && rawVal.empty();
                        auto val = (key == "depends_on" || key == "dependson") ? rawVal : Unquote(rawVal);
                        ApplyServiceProperty(current, key, val);
                    }
                }
                continue;
            }

            if (inService) {
                auto colon = line.find(':');
                if (colon == std::string::npos) continue;
                auto key = Trim(line.substr(0, colon));
                auto rawVal = Trim(line.substr(colon + 1));
                inDependsOn = (key == "depends_on" || key == "dependson") && rawVal.empty();
                auto val = (key == "depends_on" || key == "dependson") ? rawVal : Unquote(rawVal);
                ApplyServiceProperty(current, key, val);
            }
        }
        else if (section == Section::Groups) {
            // groupkey:
            if (line.back() == ':' && line.find(' ') == std::string::npos) {
                currentGroupKey = Trim(line.substr(0, line.size() - 1));
                cfg.groups[currentGroupKey] = {};
                continue;
            }
            if (!currentGroupKey.empty()) {
                auto colon = line.find(':');
                if (colon != std::string::npos) {
                    auto key = Trim(line.substr(0, colon));
                    auto val = Trim(line.substr(colon + 1));
                    if (val.size() >= 2 &&
                        ((val.front() == '"' && val.back() == '"') ||
                         (val.front() == '\'' && val.back() == '\''))) {
                        val = val.substr(1, val.size() - 2);
                    }
                    if (key == "description") {
                        cfg.groups[currentGroupKey].description = val;
                    }
                }
            }
        }
    }
    flushService();
    return cfg;
}

} // namespace

std::optional<Config> LoadConfig(const std::wstring& path) {
    std::ifstream file(std::filesystem::path(path), std::ios::binary);
    if (!file) return std::nullopt;

    std::ostringstream ss;
    ss << file.rdbuf();
    return ParseSimpleYaml(ss.str());
}

bool CreateSampleConfig(const std::wstring& path) {
    // Ensure directory exists
    auto pos = path.find_last_of(L"\\/");
    if (pos != std::wstring::npos) {
        std::wstring dir = path.substr(0, pos);
        CreateDirectoryW(dir.c_str(), nullptr); // ignore error if exists
    }

    std::ofstream out{std::filesystem::path(path)};
    if (!out) return false;

    out << R"(# Service Manager configuration
# Edit this file to add / remove services.
# Commands are executed via cmd.exe /c ...

services:
  - name: "Docker Desktop"
    start: 'net start "com.docker.service"'
    stop:  'net stop "com.docker.service"'
    group: "Infrastructure"

  - name: "Llama 8B"
    start: 'C:\tools\llama\start-8b.cmd'
    stop:  'C:\tools\llama\stop-8b.cmd'
    group: "Llama"

  - name: "Llama 70B"
    start: 'C:\tools\llama\start-70b.cmd'
    stop:  'C:\tools\llama\stop-70b.cmd'
    group: "Llama"

  - name: "My Compose Stack"
    start: 'docker compose -f C:\projects\stack\docker-compose.yml up -d'
    stop:  'docker compose -f C:\projects\stack\docker-compose.yml down'
    group: "Infrastructure"

  - name: "Some Utility"
    start: 'C:\tools\start-utility.cmd'
    stop:  'taskkill /F /IM utility.exe'

groups:
  Llama:
    description: "All Llama instances"
  Infrastructure:
    description: "Docker & system services"
)";
    return true;
}
