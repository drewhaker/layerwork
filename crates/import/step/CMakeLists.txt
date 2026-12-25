cmake_minimum_required(VERSION 3.21)
project(LayerworkStep LANGUAGES CXX)

# CMAKE_PREFIX_PATH may point at a Homebrew formula, vcpkg triplet or
# unpacked OCCT development package. Only use the STEP reader toolkits.
find_path(OCCT_INCLUDE_DIR STEPControl_Reader.hxx PATH_SUFFIXES opencascade REQUIRED)
if(APPLE)
  set(CMAKE_FIND_LIBRARY_SUFFIXES .dylib)
elseif(UNIX)
  set(CMAKE_FIND_LIBRARY_SUFFIXES .so)
endif()
# The STEP toolkit was renamed in OCCT 7.8.
get_filename_component(OCCT_PREFIX "${OCCT_INCLUDE_DIR}/../.." ABSOLUTE)
find_library(OCCT_STEP NAMES TKDESTEP TKSTEP
  PATHS "${OCCT_PREFIX}/lib" "${OCCT_PREFIX}/lib/${CMAKE_LIBRARY_ARCHITECTURE}"
  NO_DEFAULT_PATH REQUIRED)
get_filename_component(OCCT_LIB_DIR "${OCCT_STEP}" DIRECTORY)

add_executable(layerwork-step reader.cpp isolation.hxx)
target_compile_features(layerwork-step PRIVATE cxx_std_17)
set_target_properties(layerwork-step PROPERTIES CXX_EXTENSIONS NO)
target_include_directories(layerwork-step SYSTEM PRIVATE "${OCCT_INCLUDE_DIR}")
target_link_libraries(layerwork-step PRIVATE "${OCCT_STEP}")
foreach(toolkit IN ITEMS TKXSBase TKMesh TKTopAlgo TKBRep TKMath TKernel)
  # Do not mix different OCCT releases on hosts with more than one SDK.
  find_library(OCCT_${toolkit} NAMES ${toolkit} PATHS "${OCCT_LIB_DIR}" NO_DEFAULT_PATH REQUIRED)
  target_link_libraries(layerwork-step PRIVATE "${OCCT_${toolkit}}")
endforeach()

if(WIN32)
  target_compile_definitions(layerwork-step PRIVATE NOMINMAX WIN32_LEAN_AND_MEAN _USE_MATH_DEFINES)
elseif(APPLE)
  # Keep development installs runnable with Homebrew. The distribution
  # step runs bundle_macos.py to make the app independent of this prefix.
  target_link_options(layerwork-step PRIVATE -Wl,-headerpad_max_install_names)
  set_target_properties(layerwork-step PROPERTIES
    BUILD_WITH_INSTALL_RPATH YES INSTALL_RPATH "${OCCT_LIB_DIR}")
endif()

# --prefix is the directory containing the Layerwork executable.
if(WIN32)
  # Copy the release DLL closure, including any optional vcpkg dependencies.
  # The Visual C++ runtime comes from the redistributable, never System32.
  if(POLICY CMP0207)
    cmake_policy(SET CMP0207 NEW)
  endif()
  # Older CMake versions also return mixed paths such as
  # C:\Windows\system32/advapi32.dll. Stop recursion at the OS boundary.
  set(system32_regex [=[[/\\][Ss][Yy][Ss][Tt][Ee][Mm]32[/\\]]=])
  get_filename_component(OCCT_BIN_DIR "${OCCT_LIB_DIR}/../bin" ABSOLUTE)
  install(TARGETS layerwork-step
    RUNTIME_DEPENDENCIES
      DIRECTORIES "${OCCT_BIN_DIR}"
      PRE_EXCLUDE_REGEXES "^api-ms-" "^ext-ms-"
      POST_EXCLUDE_REGEXES "${system32_regex}" "^.:/[Ww][Ii][Nn][Dd][Oo][Ww][Ss]/"
    RUNTIME DESTINATION .)
  if(MSVC)
    set(CMAKE_INSTALL_SYSTEM_RUNTIME_DESTINATION .)
    include(InstallRequiredSystemLibraries)
  endif()
else()
  install(TARGETS layerwork-step RUNTIME DESTINATION .)
endif()
