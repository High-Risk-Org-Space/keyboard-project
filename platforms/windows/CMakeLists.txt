cmake_minimum_required(VERSION 3.20)
project(kb_windows_ime LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

if(WIN32 AND NOT CMAKE_SIZEOF_VOID_P EQUAL 8)
    message(FATAL_ERROR "AGENTS.md policy: Windows target must be x64 (64-bit) only.")
endif()

set(KB_FFI_INCLUDE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../../crates/kb-ffi/include"
    CACHE PATH "Path to kb_ime.h include directory")

# Shared Named-Pipe IPC framing library (pure C++17, testable on Linux & Windows)
add_library(kb_ipc STATIC
    ipc/src/kb_ipc.cpp
)
target_include_directories(kb_ipc PUBLIC
    ${CMAKE_CURRENT_SOURCE_DIR}/ipc/include
)
if(MSVC)
    target_compile_options(kb_ipc PRIVATE /W4 /WX)
else()
    target_compile_options(kb_ipc PRIVATE -Wall -Wextra -Werror)
endif()

enable_testing()
add_executable(test_kb_ipc
    ipc/tests/test_kb_ipc.cpp
)
target_link_libraries(test_kb_ipc PRIVATE kb_ipc)
add_test(NAME kb_ipc_framing COMMAND test_kb_ipc)

add_executable(test_kb_pipe_security
    ipc/tests/test_kb_pipe_security.cpp
)
target_link_libraries(test_kb_pipe_security PRIVATE kb_ipc)
add_test(NAME kb_pipe_security COMMAND test_kb_pipe_security)

add_executable(test_kb_input_scope
    ipc/tests/test_kb_input_scope.cpp
)
target_link_libraries(test_kb_input_scope PRIVATE kb_ipc)
add_test(NAME kb_input_scope COMMAND test_kb_input_scope)

if(WIN32)
    add_subdirectory(tsf-dll)
    add_subdirectory(daemon)
endif()

if(WIN32)
    # Simulated-event runtime harness (daemon + IPC + real EDIT/SendInput/TSF
    # activation attempt). Standalone exe, not a ctest test: it needs the
    # built daemon/DLLs and a dictionary, which scripts/ci/windows-sim.ps1
    # wires up with timeouts and log capture.
    add_executable(kb-win-sim
        sim/kb_win_sim.cpp
    )
    target_compile_definitions(kb-win-sim PRIVATE UNICODE _UNICODE NOMINMAX)
    if(MSVC)
        target_compile_options(kb-win-sim PRIVATE /W4 /utf-8)
    endif()
    target_link_libraries(kb-win-sim PRIVATE
        kb_ipc
        user32
        advapi32
        ole32
        oleaut32
        uuid
    )
    set_target_properties(kb-win-sim PROPERTIES OUTPUT_NAME "kb-win-sim")
endif()
