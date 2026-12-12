function(vise_compat_warnings target)
    if(MSVC)
        target_compile_options(${target} PRIVATE /W4 $<$<COMPILE_LANGUAGE:CXX>:/permissive-> /utf-8)
    else()
        target_compile_options(${target} PRIVATE -Wall -Wextra -Wpedantic)
    endif()
endfunction()

add_library(vise_mock_shvi_fixture SHARED mock_shvi_plugin.cpp)
target_link_libraries(vise_mock_shvi_fixture PRIVATE vise::compat_sdk)
set_target_properties(vise_mock_shvi_fixture PROPERTIES
    PREFIX ""
    SUFFIX ".asi"
)
if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    target_link_options(vise_mock_shvi_fixture PRIVATE -Wl,--hash-style=both)
endif()
vise_compat_warnings(vise_mock_shvi_fixture)

set(_compat_cfg_content [=[
#pragma once
constexpr auto mock_shvi_fixture_path = u8R"vise($<TARGET_FILE:vise_mock_shvi_fixture>)vise";
]=])

if(WIN32 AND TARGET vise_compat_vicehook)
    add_library(vise_mock_vicehook_fixture SHARED mock_vicehook_plugin.cpp)
    target_link_libraries(vise_mock_vicehook_fixture PRIVATE vise::compat_vicehook)
    set_target_properties(vise_mock_vicehook_fixture PROPERTIES
        PREFIX ""
        SUFFIX ".asi"
    )
    vise_compat_warnings(vise_mock_vicehook_fixture)

    string(APPEND _compat_cfg_content [=[
constexpr auto vicehook_dll_path = u8R"vise($<TARGET_FILE:vise_compat_vicehook>)vise";
constexpr auto mock_vicehook_fixture_path = u8R"vise($<TARGET_FILE:vise_mock_vicehook_fixture>)vise";
]=])
endif()

file(GENERATE OUTPUT "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>/compat_test_config.hpp"
    CONTENT "${_compat_cfg_content}")

add_executable(vise_compat_layer_tests
    compat_layer_tests.cpp
    compat_c11_check.c
)
target_include_directories(vise_compat_layer_tests PRIVATE
    "${CMAKE_CURRENT_BINARY_DIR}/$<CONFIG>"
)
target_link_libraries(vise_compat_layer_tests PRIVATE
    vise::offline_core
    vise::compat_vicehook_headers
)
add_dependencies(vise_compat_layer_tests vise_mock_shvi_fixture)
if(WIN32 AND TARGET vise_mock_vicehook_fixture)
    add_dependencies(vise_compat_layer_tests
        vise_compat_vicehook
        vise_mock_vicehook_fixture
    )
endif()
vise_compat_warnings(vise_compat_layer_tests)

foreach(scenario IN ITEMS overlay joaat_registry sdk_headers shvi_asi)
    add_test(NAME vise.compat.${scenario}
             COMMAND vise_compat_layer_tests ${scenario})
    set_tests_properties(vise.compat.${scenario} PROPERTIES TIMEOUT 15)
endforeach()

if(WIN32 AND TARGET vise_mock_vicehook_fixture)
    add_test(NAME vise.compat.vicehook_asi
             COMMAND vise_compat_layer_tests vicehook_asi)
    set_tests_properties(vise.compat.vicehook_asi PROPERTIES TIMEOUT 15)
endif()
