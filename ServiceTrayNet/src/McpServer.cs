using System;
using System.IO;
using System.Text;
using System.Text.Json;

namespace ServiceTrayNet;

public static class McpServer
{
    public static int RunStdioServer()
    {
        Logger.Instance.Info("MCP Stdio Server session started.");

        using var stdin = Console.OpenStandardInput();
        using var stdout = Console.OpenStandardOutput();
        using var reader = new StreamReader(stdin, new UTF8Encoding(false));
        using var writer = new StreamWriter(stdout, new UTF8Encoding(false)) { AutoFlush = true, NewLine = "\n" };

        string? line;
        while ((line = reader.ReadLine()) != null)
        {
            if (string.IsNullOrWhiteSpace(line)) continue;

            Logger.Instance.Debug($"MCP Request: {line}");

            try
            {
                using var doc = JsonDocument.Parse(line);
                var root = doc.RootElement;

                string method = root.TryGetProperty("method", out var mProp) ? mProp.GetString() ?? "" : "";
                string idRaw = root.TryGetProperty("id", out var idProp) ? idProp.GetRawText() : "null";

                if (method == "initialize")
                {
                    string resp = $"{{\"jsonrpc\":\"2.0\",\"id\":{idRaw},\"result\":{{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"servicemanager\",\"version\":\"1.0.0\"}}}}}}";
                    writer.WriteLine(resp);
                    Logger.Instance.Debug($"MCP Response: {resp}");
                }
                else if (method == "notifications/initialized")
                {
                    Logger.Instance.Debug("MCP Client initialized.");
                }
                else if (method == "ping")
                {
                    writer.WriteLine($"{{\"jsonrpc\":\"2.0\",\"id\":{idRaw},\"result\":{{}}}}");
                }
                else if (method == "tools/list")
                {
                    string resp = BuildToolsListJson(idRaw);
                    writer.WriteLine(resp);
                    Logger.Instance.Debug($"MCP Response: tools/list ({resp.Length} bytes)");
                }
                else if (method == "tools/call")
                {
                    if (!root.TryGetProperty("params", out var paramsEl))
                    {
                        WriteError(writer, idRaw, -32602, "Missing params");
                        continue;
                    }

                    string toolName = paramsEl.TryGetProperty("name", out var nProp) ? nProp.GetString() ?? "" : "";
                    JsonElement argsEl = paramsEl.TryGetProperty("arguments", out var aProp) ? aProp : default;

                    string? pipeReq = BuildPipeRequest(toolName, argsEl);
                    if (pipeReq == null)
                    {
                        WriteError(writer, idRaw, -32601, $"Unknown tool: {toolName}");
                        continue;
                    }

                    bool ok = NamedPipeClient.SendRequest(pipeReq, out string pipeResp);
                    string toolOutput = ok ? pipeResp : $"Error communicating with ServiceManager tray app: {pipeResp}";
                    string resp = MakeToolResult(idRaw, toolOutput, !ok);
                    writer.WriteLine(resp);
                    Logger.Instance.Debug($"MCP Response for {toolName}: {resp}");
                }
                else if (idRaw != "null")
                {
                    WriteError(writer, idRaw, -32601, $"Method not found: {method}");
                }
            }
            catch (Exception ex)
            {
                Logger.Instance.Error($"MCP JSON parse/dispatch error: {ex.Message}");
                WriteError(writer, "null", -32700, $"Parse error: {ex.Message}");
            }
        }

        Logger.Instance.Info("MCP Stdio Server session ended.");
        return 0;
    }

    private static string? BuildPipeRequest(string toolName, JsonElement argsEl)
    {
        string GetArg(string prop)
        {
            if (argsEl.ValueKind == JsonValueKind.Object && argsEl.TryGetProperty(prop, out var v))
            {
                return v.GetString() ?? "";
            }
            return "";
        }

        return toolName switch
        {
            "list_services"      => string.IsNullOrEmpty(GetArg("group"))
                                        ? "{\"action\":\"list\"}"
                                        : JsonSerializer.Serialize(new { action = "list", group = GetArg("group") }),
            "get_service_status" => JsonSerializer.Serialize(new { action = "get_service", service = GetArg("name") }),
            "start_service"      => JsonSerializer.Serialize(new { action = "start", service = GetArg("name") }),
            "stop_service"       => JsonSerializer.Serialize(new { action = "stop", service = GetArg("name") }),
            "restart_service"    => JsonSerializer.Serialize(new { action = "restart", service = GetArg("name") }),
            "start_group"        => JsonSerializer.Serialize(new { action = "start_group", group = GetArg("group") }),
            "stop_group"         => JsonSerializer.Serialize(new { action = "stop_group", group = GetArg("group") }),
            _                    => null
        };
    }

    private static string BuildToolsListJson(string idRaw)
    {
        return $"{{\"jsonrpc\":\"2.0\",\"id\":{idRaw},\"result\":{{\"tools\":[" +
               "{\"name\":\"list_services\",\"description\":\"List all managed services, their groups, ports, and live running states.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"group\":{\"type\":\"string\",\"description\":\"Optional group name to filter by\"}},\"required\":[]}}," +
               "{\"name\":\"start_service\",\"description\":\"Start a service by its exact name.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\",\"description\":\"Exact name of the service to start\"}},\"required\":[\"name\"]}}," +
               "{\"name\":\"stop_service\",\"description\":\"Stop a running service by its exact name.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\",\"description\":\"Exact name of the service to stop\"}},\"required\":[\"name\"]}}," +
               "{\"name\":\"restart_service\",\"description\":\"Restart a service by its exact name.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\",\"description\":\"Exact name of the service to restart\"}},\"required\":[\"name\"]}}," +
               "{\"name\":\"get_service_status\",\"description\":\"Get real-time running status and details for a specific service.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\",\"description\":\"Exact name of the service\"}},\"required\":[\"name\"]}}," +
               "{\"name\":\"start_group\",\"description\":\"Start all services in a specific group.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"group\":{\"type\":\"string\",\"description\":\"Name of the group to start\"}},\"required\":[\"group\"]}}," +
               "{\"name\":\"stop_group\",\"description\":\"Stop all services in a specific group.\",\"inputSchema\":{\"type\":\"object\",\"properties\":{\"group\":{\"type\":\"string\",\"description\":\"Name of the group to stop\"}},\"required\":[\"group\"]}}" +
               "]}}";
    }

    private static string MakeToolResult(string idRaw, string textResult, bool isError)
    {
        var escaped = JsonSerializer.Serialize(textResult);
        var errField = isError ? ",\"isError\":true" : "";
        return $"{{\"jsonrpc\":\"2.0\",\"id\":{idRaw},\"result\":{{\"content\":[{{\"type\":\"text\",\"text\":{escaped}}}]{errField}}}}}";
    }

    private static void WriteError(StreamWriter writer, string idRaw, int code, string message)
    {
        var escaped = JsonSerializer.Serialize(message);
        writer.WriteLine($"{{\"jsonrpc\":\"2.0\",\"id\":{idRaw},\"error\":{{\"code\":{code},\"message\":{escaped}}}}}");
    }
}
