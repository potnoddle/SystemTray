#pragma once

#include <windows.h>
#include <string>

namespace NamedPipeClient {

// Sends a JSON request string to the running ServiceManager via Named Pipe and returns the JSON response.
// Returns false on connection/communication failure.
bool SendRequest(const std::string& requestJson, std::string& outResponse, DWORD timeoutMs = 5000);

// Checks if the ServiceManager Named Pipe is available (i.e. tray app is running)
bool IsServerAvailable();

} // namespace NamedPipeClient
