add_executable(kb-daemon WIN32
    src/main.cpp
    src/pipe_server.cpp
    src/d2d_ui.cpp
    src/candidate_window.cpp
    src/status_bar.cpp
    src/popup_panel.cpp
    src/report_dialog.cpp
)

target_compile_definitions(kb-daemon PRIVATE UNICODE _UNICODE NOMINMAX)

target_include_directories(kb-daemon PRIVATE
    ${CMAKE_CURRENT_SOURCE_DIR}/include
    ${KB_FFI_INCLUDE_DIR}
)

if(DEFINED KB_FFI_LIBRARY AND EXISTS "${KB_FFI_LIBRARY}")
    target_link_libraries(kb-daemon PRIVATE "${KB_FFI_LIBRARY}")
else()
    message(WARNING "KB_FFI_LIBRARY not set or not found; pass -DKB_FFI_LIBRARY=<path/to/kb_ffi.lib|dll.a> when linking kb-daemon.")
endif()

target_link_libraries(kb-daemon PRIVATE
    kb_ipc
    d2d1
    dwrite
    user32
    gdi32
    advapi32
    ole32
    shell32
    winhttp
)

set_target_properties(kb-daemon PROPERTIES
    CXX_STANDARD 17
    CXX_STANDARD_REQUIRED ON
    OUTPUT_NAME "kb-daemon"
)
