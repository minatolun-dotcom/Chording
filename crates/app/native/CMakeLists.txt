cmake_minimum_required(VERSION 3.22)
project(chordai_stems LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)

if(NOT DEFINED ENGINE_DIR)
  message(FATAL_ERROR "ENGINE_DIR must point at the demucs-android source tree")
endif()

set(SDENGINE_TOOLS OFF CACHE BOOL "" FORCE)
set(SDENGINE_JNI OFF CACHE BOOL "" FORCE)
add_subdirectory("${ENGINE_DIR}" "${CMAKE_CURRENT_BINARY_DIR}/demucs-android" EXCLUDE_FROM_ALL)

add_library(sdengine_c SHARED sdengine_c.cpp)
target_include_directories(sdengine_c PRIVATE "${ENGINE_DIR}/src")
target_compile_options(sdengine_c PRIVATE -O3 -fexceptions -frtti)
target_link_libraries(sdengine_c PRIVATE sdengine)
target_link_options(sdengine_c PRIVATE "-Wl,-z,max-page-size=16384")
set_target_properties(sdengine_c PROPERTIES OUTPUT_NAME sdengine)
