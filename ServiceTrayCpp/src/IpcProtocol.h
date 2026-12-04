#pragma once

#include <string>
#include <vector>

namespace IpcProtocol {

inline const wchar_t* PIPE_NAME = L"\\\\.\\pipe\\ServiceManager";

// Action commands supported over the Named Pipe
inline const char* CMD_LIST        = "list";
inline const char* CMD_GET_SERVICE = "get_service";
inline const char* CMD_START       = "start";
inline const char* CMD_STOP        = "stop";
inline const char* CMD_RESTART     = "restart";
inline const char* CMD_START_GROUP = "start_group";
inline const char* CMD_STOP_GROUP  = "stop_group";
inline const char* CMD_STATUS      = "status";
inline const char* CMD_RELOAD      = "reload";

} // namespace IpcProtocol
