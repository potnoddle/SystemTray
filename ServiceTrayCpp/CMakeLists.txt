cmake_minimum_required(VERSION 3.16)
project(ServiceManager VERSION 1.0.0 LANGUAGES CXX RC)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

if(NOT WIN32)
    message(FATAL_ERROR "This project is Windows-only (Win32 tray API).")
endif()

add_executable(ServiceManager WIN32
    src/main.cpp
    src/Config.cpp
    src/TrayApp.cpp
    src/Logger.cpp
    src/NamedPipeServer.cpp
    src/NamedPipeClient.cpp
    src/McpServer.cpp
    src/CliHandler.cpp
    src/resource.rc
)

target_include_directories(ServiceManager PRIVATE src)
target_compile_definitions(ServiceManager PRIVATE UNICODE _UNICODE)

if(MINGW)
    target_link_options(ServiceManager PRIVATE -municode -static)
endif()

target_link_libraries(ServiceManager PRIVATE
    shell32
    user32
    gdi32
    shlwapi
    ws2_32
    advapi32
)

add_custom_command(TARGET ServiceManager POST_BUILD
    COMMAND ${CMAKE_COMMAND} -E make_directory "$<TARGET_FILE_DIR:ServiceManager>/config"
    COMMAND ${CMAKE_COMMAND} -E copy_if_different
            "${PROJECT_SOURCE_DIR}/config/services.default.yaml"
            "$<TARGET_FILE_DIR:ServiceManager>/config/services.default.yaml"
    COMMAND ${CMAKE_COMMAND} -E copy_if_different
            "${PROJECT_SOURCE_DIR}/src/gear.ico"
            "$<TARGET_FILE_DIR:ServiceManager>/gear.ico"
)

if(EXISTS "${PROJECT_SOURCE_DIR}/config/services.yaml")
    add_custom_command(TARGET ServiceManager POST_BUILD
        COMMAND ${CMAKE_COMMAND} -E copy_if_different
                "${PROJECT_SOURCE_DIR}/config/services.yaml"
                "$<TARGET_FILE_DIR:ServiceManager>/config/services.yaml"
    )
endif()
