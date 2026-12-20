cmake_minimum_required(VERSION 3.20)
project(bungee_render LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

set(BUNGEE_SOURCE_DIR "" CACHE PATH "Pinned Bungee source checkout (under .deps/bungee)")
if(NOT BUNGEE_SOURCE_DIR)
  message(FATAL_ERROR "BUNGEE_SOURCE_DIR must point at the pinned Bungee checkout")
endif()
get_filename_component(BUNGEE_SOURCE_DIR "${BUNGEE_SOURCE_DIR}" ABSOLUTE)
if(NOT EXISTS "${BUNGEE_SOURCE_DIR}/bungee/Bungee.h")
  message(FATAL_ERROR "BUNGEE_SOURCE_DIR does not look like a Bungee checkout: ${BUNGEE_SOURCE_DIR}")
endif()

if(MSVC)
  set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")
endif()

file(GLOB BUNGEE_SOURCES "${BUNGEE_SOURCE_DIR}/src/*.cpp")

add_library(pffft STATIC
  "${BUNGEE_SOURCE_DIR}/submodules/pffft/pffft.c"
  "${BUNGEE_SOURCE_DIR}/submodules/pffft/fftpack.c"
)
target_include_directories(pffft PUBLIC "${BUNGEE_SOURCE_DIR}/submodules/pffft")
target_compile_definitions(pffft PRIVATE _USE_MATH_DEFINES)
if(MSVC)
  target_compile_options(pffft PRIVATE /fp:fast)
else()
  target_compile_options(pffft PRIVATE -ffast-math -fno-finite-math-only -fno-exceptions)
endif()

add_library(bungee STATIC ${BUNGEE_SOURCES})
target_include_directories(bungee
  PUBLIC "${BUNGEE_SOURCE_DIR}"
  PRIVATE "${BUNGEE_SOURCE_DIR}/submodules/eigen" "${BUNGEE_SOURCE_DIR}/submodules/pffft"
)
target_compile_definitions(bungee PRIVATE
  BUNGEE_SELF_TEST=0
  eigen_assert=BUNGEE_ASSERT1
  EIGEN_DONT_PARALLELIZE=1
  BUNGEE_VERSION="v2.4.43-f52feafedd8e7423982daba1a9a48f7ddfd76f85"
)
if(NOT MSVC)
  target_compile_options(bungee PRIVATE -fwrapv)
endif()
target_link_libraries(bungee PRIVATE pffft)

add_executable(bungee-render bungee_render.cpp)
target_link_libraries(bungee-render PRIVATE bungee)
set_target_properties(bungee-render PROPERTIES RUNTIME_OUTPUT_NAME "bungee-render")
if(MSVC)
  target_compile_options(bungee-render PRIVATE /W4 /EHsc /D_CRT_SECURE_NO_WARNINGS)
endif()
