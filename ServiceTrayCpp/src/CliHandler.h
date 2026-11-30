#pragma once

#include <string>
#include <vector>

namespace CliHandler {

// Returns true if args were handled in CLI mode, false if no CLI flags were passed (should start GUI tray app).
bool HandleCommandLine(int argc, wchar_t* argv[]);

} // namespace CliHandler
