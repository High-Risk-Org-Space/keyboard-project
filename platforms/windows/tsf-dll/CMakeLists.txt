add_library(kb_tsf SHARED
    src/dllmain.cpp
    src/text_service.cpp
    src/key_event_sink.cpp
    src/composition_sink.cpp
    src/pipe_client.cpp
    src/kb_tsf.def
)

target_compile_definitions(kb_tsf PRIVATE UNICODE _UNICODE NOMINMAX)

target_include_directories(kb_tsf PRIVATE
    ${CMAKE_CURRENT_SOURCE_DIR}/include
)

target_link_libraries(kb_tsf PRIVATE
    kb_ipc
    ole32
    oleaut32
    advapi32
    user32
    uuid
)

set_target_properties(kb_tsf PROPERTIES
    CXX_STANDARD 17
    CXX_STANDARD_REQUIRED ON
    PREFIX ""
    OUTPUT_NAME "kb_tsf"
)
