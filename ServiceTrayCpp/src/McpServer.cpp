#include "McpServer.h"
#include "NamedPipeClient.h"
#include "JsonHelper.h"
#include "Logger.h"
#include <iostream>
#include <string>
#include <io.h>
#include <fcntl.h>

namespace McpServer {

static std::string BuildToolsListJson(const std::string& id) {
    std::string s;
    s += "{\"jsonrpc\":\"2.0\",\"id\":" + id + ",\"result\":{\"tools\":[";

    // 1. list_services
    s += "{\"name\":\"list_services\",\"description\":\"List all managed services, their groups, ports, and live running states.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"group\":{\"type\":\"string\",\"description\":\"Optional group name to filter by\"}},\"required\":[]}},";

    // 2. start_service
    s += "{\"name\":\"start_service\",\"description\":\"Start a service by its exact name.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\",\"description\":\"Exact name of the service to start\"}},\"required\":[\"name\"]}},";

    // 3. stop_service
    s += "{\"name\":\"stop_service\",\"description\":\"Stop a running service by its exact name.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\",\"description\":\"Exact name of the service to stop\"}},\"required\":[\"name\"]}},";

    // 4. restart_service
    s += "{\"name\":\"restart_service\",\"description\":\"Restart a service by its exact name.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\",\"description\":\"Exact name of the service to restart\"}},\"required\":[\"name\"]}},";

    // 5. get_service_status
    s += "{\"name\":\"get_service_status\",\"description\":\"Get real-time running status and details for a specific service.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\",\"description\":\"Exact name of the service\"}},\"required\":[\"name\"]}},";

    // 6. start_group
    s += "{\"name\":\"start_group\",\"description\":\"Start all services in a specific group.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"group\":{\"type\":\"string\",\"description\":\"Name of the group to start\"}},\"required\":[\"group\"]}},";

    // 7. stop_group
    s += "{\"name\":\"stop_group\",\"description\":\"Stop all services in a specific group.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"group\":{\"type\":\"string\",\"description\":\"Name of the group to stop\"}},\"required\":[\"group\"]}}";

    s += "]}}";
    return s;
}

static std::string MakeToolResult(const std::string& id, const std::string& textResult, bool isError = false) {
    std::string s = "{\"jsonrpc\":\"2.0\",\"id\":" + id + ",\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"" + JsonHelper::Escape(textResult) + "\"}]";
    if (isError) {
        s += ",\"isError\":true";
    }
    s += "}}";
    return s;
}

int RunStdioServer() {
    _setmode(_fileno(stdin), _O_BINARY);
    _setmode(_fileno(stdout), _O_BINARY);

    LOG_INFO("MCP Stdio Server session started.");

    std::string line;
    while (std::getline(std::cin, line)) {
        if (line.empty() || line == "\r") continue;
        if (!line.empty() && line.back() == '\r') {
            line.pop_back();
        }

        LOG_DEBUG("MCP Request: " + line);

        std::string method = JsonHelper::GetStringField(line, "method");
        std::string id = JsonHelper::GetRawField(line, "id");
        if (id.empty()) id = "null";

        if (method == "initialize") {
            std::string resp = "{\"jsonrpc\":\"2.0\",\"id\":" + id +
                ",\"result\":{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{\"tools\":{}},\"serverInfo\":{\"name\":\"servicemanager\",\"version\":\"1.0.0\"}}}";
            std::cout << resp << "\n" << std::flush;
            LOG_DEBUG("MCP Response: " + resp);
        }
        else if (method == "notifications/initialized") {
            // No response required for notifications
            LOG_DEBUG("MCP Client initialized.");
        }
        else if (method == "ping") {
            std::string resp = "{\"jsonrpc\":\"2.0\",\"id\":" + id + ",\"result\":{}}";
            std::cout << resp << "\n" << std::flush;
        }
        else if (method == "tools/list") {
            std::string resp = BuildToolsListJson(id);
            std::cout << resp << "\n" << std::flush;
            LOG_DEBUG("MCP Response: tools/list (" + std::to_string(resp.size()) + " bytes)");
        }
        else if (method == "tools/call") {
            std::string toolName = JsonHelper::GetStringField(line, "name");
            std::string argsBlock;
            size_t argsPos = line.find("\"arguments\"");
            if (argsPos != std::string::npos) {
                argsBlock = line.substr(argsPos);
            } else {
                argsBlock = line;
            }

            std::string pipeReq;

            if (toolName == "list_services") {
                std::string group = JsonHelper::GetStringField(argsBlock, "group");
                if (!group.empty()) {
                    pipeReq = "{\"action\":\"list\",\"group\":\"" + JsonHelper::Escape(group) + "\"}";
                } else {
                    pipeReq = "{\"action\":\"list\"}";
                }
            }
            else if (toolName == "start_service") {
                std::string target = JsonHelper::GetStringField(argsBlock, "name");
                pipeReq = "{\"action\":\"start\",\"service\":\"" + JsonHelper::Escape(target) + "\"}";
            }
            else if (toolName == "stop_service") {
                std::string target = JsonHelper::GetStringField(argsBlock, "name");
                pipeReq = "{\"action\":\"stop\",\"service\":\"" + JsonHelper::Escape(target) + "\"}";
            }
            else if (toolName == "restart_service") {
                std::string target = JsonHelper::GetStringField(argsBlock, "name");
                pipeReq = "{\"action\":\"restart\",\"service\":\"" + JsonHelper::Escape(target) + "\"}";
            }
            else if (toolName == "get_service_status") {
                std::string target = JsonHelper::GetStringField(argsBlock, "name");
                pipeReq = "{\"action\":\"get_service\",\"service\":\"" + JsonHelper::Escape(target) + "\"}";
            }
            else if (toolName == "start_group") {
                std::string group = JsonHelper::GetStringField(argsBlock, "group");
                pipeReq = "{\"action\":\"start_group\",\"group\":\"" + JsonHelper::Escape(group) + "\"}";
            }
            else if (toolName == "stop_group") {
                std::string group = JsonHelper::GetStringField(argsBlock, "group");
                pipeReq = "{\"action\":\"stop_group\",\"group\":\"" + JsonHelper::Escape(group) + "\"}";
            }
            else {
                std::string errResp = "{\"jsonrpc\":\"2.0\",\"id\":" + id + ",\"error\":{\"code\":-32601,\"message\":\"Unknown tool: " + JsonHelper::Escape(toolName) + "\"}}";
                std::cout << errResp << "\n" << std::flush;
                continue;
            }

            std::string pipeResp;
            bool ok = NamedPipeClient::SendRequest(pipeReq, pipeResp);
            std::string toolOutput = ok ? pipeResp : ("Error communicating with ServiceManager tray app: " + pipeResp);

            std::string resp = MakeToolResult(id, toolOutput, !ok);
            std::cout << resp << "\n" << std::flush;
            LOG_DEBUG("MCP Response for " + toolName + ": " + resp);
        }
        else {
            if (id != "null") {
                std::string errResp = "{\"jsonrpc\":\"2.0\",\"id\":" + id + ",\"error\":{\"code\":-32601,\"message\":\"Method not found: " + JsonHelper::Escape(method) + "\"}}";
                std::cout << errResp << "\n" << std::flush;
            }
        }
    }

    LOG_INFO("MCP Stdio Server session ended.");
    return 0;
}

} // namespace McpServer
