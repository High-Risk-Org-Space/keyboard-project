cmake_minimum_required(VERSION 3.16)
project(fcitx5-kb-ime LANGUAGES CXX)

# fcitx5 headers on newer Ubuntu need C++20 (std::span, starts_with)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

# Enforce x86_64 target architecture on Linux per AGENTS.md
if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    if(NOT CMAKE_SYSTEM_PROCESSOR MATCHES "^(x86_64|amd64|AMD64)$")
        message(FATAL_ERROR "Unsupported Linux architecture '${CMAKE_SYSTEM_PROCESSOR}': only x86_64/amd64 is supported.")
    endif()
endif()

option(BUILD_FCITX5_ADDON "Build the Fcitx5 C++ addon shared library" ON)
option(BUILD_TESTING "Build standalone C++ unit tests for KbImeAdapter" ON)

set(KB_FFI_INCLUDE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../../crates/kb-ffi/include")

if(BUILD_FCITX5_ADDON)
    find_package(Fcitx5Core REQUIRED)

    find_library(KB_FFI_LIBRARY
        NAMES kb_ffi
        PATHS
            "${CMAKE_CURRENT_SOURCE_DIR}/../../target/release"
            "${CMAKE_CURRENT_SOURCE_DIR}/../../target/debug"
        NO_DEFAULT_PATH
    )
    if(NOT KB_FFI_LIBRARY)
        find_library(KB_FFI_LIBRARY NAMES kb_ffi)
    endif()
    if(NOT KB_FFI_LIBRARY)
        message(FATAL_ERROR "libkb_ffi not found. Build crates/kb-ffi first (cargo build --release -p kb-ffi).")
    endif()

    add_library(kb-ime MODULE
        src/kb_ime_adapter.cpp
        src/kb_ime_engine.cpp
    )
    set_target_properties(kb-ime PROPERTIES
        PREFIX ""
        CXX_VISIBILITY_PRESET hidden
    )
    target_include_directories(kb-ime PRIVATE
        "${CMAKE_CURRENT_SOURCE_DIR}/src"
        "${KB_FFI_INCLUDE_DIR}"
    )
    target_link_libraries(kb-ime PRIVATE
        Fcitx5::Core
        "${KB_FFI_LIBRARY}"
    )

    if(DEFINED FCITX_INSTALL_ADDONDIR)
        set(ADDON_INSTALL_DIR "${FCITX_INSTALL_ADDONDIR}")
    else()
        set(ADDON_INSTALL_DIR "${CMAKE_INSTALL_LIBDIR}/fcitx5")
    endif()

    if(DEFINED FCITX_INSTALL_PKGDATADIR)
        set(PKGDATA_INSTALL_DIR "${FCITX_INSTALL_PKGDATADIR}")
    else()
        set(PKGDATA_INSTALL_DIR "${CMAKE_INSTALL_DATADIR}/fcitx5")
    endif()

    install(TARGETS kb-ime DESTINATION "${ADDON_INSTALL_DIR}")
    install(FILES data/kb-ime.conf DESTINATION "${PKGDATA_INSTALL_DIR}/addon")
    install(FILES data/kb-ime-im.conf DESTINATION "${PKGDATA_INSTALL_DIR}/inputmethod" RENAME kb-ime.conf)

    # Simulated-event harness: real KbImeEngine + adapter + libkb_ffi +
    # dictionary, driven through real fcitx InputContext objects.
    # Usage: kb_ime_sim_test <kb_dict.bin> <fresh-user-data-dir>
    # (see scripts/ci/linux-sim.sh; not registered with ctest because it
    # needs a compiled dictionary path supplied by the caller).
    add_executable(kb_ime_sim_test
        src/kb_ime_adapter.cpp
        src/kb_ime_engine.cpp
        tests/kb_ime_sim_test.cpp
    )
    target_include_directories(kb_ime_sim_test PRIVATE
        "${CMAKE_CURRENT_SOURCE_DIR}/src"
        "${KB_FFI_INCLUDE_DIR}"
    )
    target_link_libraries(kb_ime_sim_test PRIVATE
        Fcitx5::Core
        "${KB_FFI_LIBRARY}"
    )
    # kb_ime_engine.cpp defines the addon factory entry point; that is
    # harmless in an executable.
    set_target_properties(kb_ime_sim_test PROPERTIES ENABLE_EXPORTS ON)
endif()

if(BUILD_TESTING)
    enable_testing()
    add_executable(kb_ime_adapter_test
        src/kb_ime_adapter.cpp
        tests/kb_ime_adapter_test.cpp
    )
    target_include_directories(kb_ime_adapter_test PRIVATE
        "${CMAKE_CURRENT_SOURCE_DIR}/src"
        "${KB_FFI_INCLUDE_DIR}"
    )
    add_test(NAME kb_ime_adapter_test COMMAND kb_ime_adapter_test)
endif()
