#pragma once

namespace McpServer {

// Runs the native C++ Model Context Protocol (MCP) server over stdin / stdout.
// Returns process exit code.
int RunStdioServer();

} // namespace McpServer
