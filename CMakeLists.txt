cmake_minimum_required(VERSION 3.20)
project(cdm LANGUAGES C)

include(GNUInstallDirs)

# Global settings.
set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

option(DOWNLOADMGR_ENABLE_WARNINGS "Enable warnings for project targets" ON)
option(DOWNLOADMGR_REPRODUCIBLE_BUILD
       "Use path-stable compiler flags for reproducible binaries" OFF)
set(DOWNLOADMGR_SANITIZER "" CACHE STRING
    "Sanitizer to enable: address, undefined, or thread")
set_property(CACHE DOWNLOADMGR_SANITIZER PROPERTY STRINGS "" address undefined thread)

# Release builds map the checkout and build paths out of the objects. Combined
# with SOURCE_DATE_EPOCH this makes the compiled binaries byte-reproducible;
# package archives still depend on their packager's deterministic mode.
if(DOWNLOADMGR_REPRODUCIBLE_BUILD)
    if(CMAKE_C_COMPILER_ID MATCHES "GNU|Clang|AppleClang")
        add_compile_options(
            "-ffile-prefix-map=${CMAKE_SOURCE_DIR}=."
            "-fdebug-prefix-map=${CMAKE_SOURCE_DIR}=."
            "-fmacro-prefix-map=${CMAKE_SOURCE_DIR}=.")
    endif()
    if(NOT DEFINED ENV{SOURCE_DATE_EPOCH})
        message(WARNING
            "DOWNLOADMGR_REPRODUCIBLE_BUILD is enabled without SOURCE_DATE_EPOCH; "
            "the generated build date will not be stable")
    endif()
endif()

function(downloadmgr_enable_warnings target)
    if(NOT DOWNLOADMGR_ENABLE_WARNINGS)
        return()
    endif()

    if(MSVC)
        target_compile_options(${target} PRIVATE /W4)
    else()
        target_compile_options(${target} PRIVATE -Wall -Wextra -Wpedantic)
    endif()
endfunction()

function(downloadmgr_enable_sanitizer target)
    if(DOWNLOADMGR_SANITIZER STREQUAL "")
        return()
    endif()

    if(NOT CMAKE_C_COMPILER_ID MATCHES "GNU|Clang|AppleClang")
        message(FATAL_ERROR
            "DOWNLOADMGR_SANITIZER requires GCC or Clang-compatible compilers")
    endif()

    if(DOWNLOADMGR_SANITIZER STREQUAL "address")
        set(flags -fsanitize=address -fno-omit-frame-pointer)
    elseif(DOWNLOADMGR_SANITIZER STREQUAL "undefined")
        set(flags -fsanitize=undefined -fno-omit-frame-pointer)
    elseif(DOWNLOADMGR_SANITIZER STREQUAL "thread")
        set(flags -fsanitize=thread -fno-omit-frame-pointer)
    else()
        message(FATAL_ERROR
            "Unknown DOWNLOADMGR_SANITIZER='${DOWNLOADMGR_SANITIZER}'")
    endif()

    target_compile_options(${target} PRIVATE ${flags})
    target_link_options(${target} PRIVATE ${flags})
endfunction()

include(CTest)

# Keep FetchContent output visible during configuration.
set(FETCHCONTENT_QUIET OFF)

include(FetchContent)

# System dependencies (pkg-config)
find_package(PkgConfig REQUIRED)
pkg_check_modules(LIBNOTIFY REQUIRED IMPORTED_TARGET libnotify)
pkg_check_modules(SDL2 REQUIRED IMPORTED_TARGET sdl2)
pkg_check_modules(EPOXY REQUIRED IMPORTED_TARGET epoxy)
if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    pkg_check_modules(GIO REQUIRED IMPORTED_TARGET gio-2.0)
    pkg_check_modules(LIBSECRET QUIET IMPORTED_TARGET libsecret-1)
endif()
pkg_check_modules(LIBXML2 REQUIRED IMPORTED_TARGET libxml-2.0>=2.9)
option(DOWNLOADMGR_ENABLE_TRAY "Build the Linux tray backend when available" ON)
if(DOWNLOADMGR_ENABLE_TRAY AND CMAKE_SYSTEM_NAME STREQUAL "Linux")
    pkg_check_modules(TRAY_GIO QUIET IMPORTED_TARGET gio-2.0)
    pkg_check_modules(TRAY_MENU QUIET IMPORTED_TARGET dbusmenu-glib-0.4)
endif()
find_package(OpenGL REQUIRED)

if(BUILD_TESTING)
    pkg_check_modules(CRITERION REQUIRED IMPORTED_TARGET criterion)
endif()

# Prefer the system libcurl; use the pinned source fallback when disabled.
option(DOWNLOADMGR_USE_SYSTEM_CURL
       "Use the system libcurl instead of fetching and building curl" ON)

if(DOWNLOADMGR_USE_SYSTEM_CURL)
    find_package(CURL 7.60 REQUIRED)
    message(STATUS "Using system curl: ${CURL_VERSION_STRING}")
    message(STATUS "  include: ${CURL_INCLUDE_DIRS}")
    message(STATUS "  library: ${CURL_LIBRARIES}")

    add_library(cdm_curl INTERFACE)
    target_include_directories(cdm_curl INTERFACE ${CURL_INCLUDE_DIRS})
    target_link_libraries(cdm_curl INTERFACE ${CURL_LIBRARIES})
    # System curl is shared on Linux.
    target_compile_definitions(cdm_curl INTERFACE CURL_STATICLIB=0)
else()
    message(STATUS "Fetching curl from source (DOWNLOADMGR_USE_SYSTEM_CURL=OFF)")

    set(BUILD_CURL_EXE OFF CACHE BOOL "" FORCE)
    set(BUILD_SHARED_LIBS OFF CACHE BOOL "" FORCE)
    set(CURL_DISABLE_LDAP ON CACHE BOOL "" FORCE)
    set(CURL_DISABLE_RTMP ON CACHE BOOL "" FORCE)
    set(CURL_USE_LIBPSL OFF CACHE BOOL "" FORCE)

    FetchContent_Declare(
        curl
        GIT_REPOSITORY https://github.com/curl/curl.git
        GIT_TAG curl-8_21_0
    )
    # Keep curl's install rules out of the package.
    FetchContent_GetProperties(curl)
    if(NOT curl_POPULATED)
        FetchContent_Populate(curl)
        add_subdirectory(${curl_SOURCE_DIR} ${curl_BINARY_DIR} EXCLUDE_FROM_ALL)
    endif()

    add_library(cdm_curl INTERFACE)
    target_link_libraries(cdm_curl INTERFACE libcurl)
    target_compile_definitions(cdm_curl INTERFACE CURL_STATICLIB=1)
endif()

# SQLite3 – system library (required)
find_package(SQLite3 3.24 REQUIRED)
message(STATUS "Using system sqlite3: ${SQLite3_VERSION}")
message(STATUS "  include: ${SQLite3_INCLUDE_DIRS}")
message(STATUS "  library: ${SQLite3_LIBRARIES}")

add_library(cdm_sqlite INTERFACE)
target_include_directories(cdm_sqlite INTERFACE ${SQLite3_INCLUDE_DIRS})
target_link_libraries(cdm_sqlite INTERFACE ${SQLite3_LIBRARIES})

# Vendor (third‑party) static library
add_library(cdm_vendor STATIC
    src/vendor/cJSON.c
    src/vendor/tinyfiledialogs.c
    src/vendor/tomlc17.c
)
target_include_directories(cdm_vendor PUBLIC src/vendor)

# Project source groups
set(PLATFORM_SOURCES
    src/platform/bandwidth.c
    src/platform/curl_client.c
    src/platform/daemon_autostart.c
    src/platform/diskspace.c
    src/platform/file_io.c
    src/platform/install_source.c
    src/platform/ipc_socket.c
    src/platform/log_sink.c
    src/platform/open_path.c
    src/platform/paths.c
    src/platform/secrets.c
    src/platform/sha256.c
    src/platform/spawn.c
    src/platform/thread.c
    src/platform/tray.c
)

# The update primitives have one implementation per OS. POSIX hosts share the
# versioned-directory + symlink adapter; macOS adds app-bundle swapping and
# Windows uses Win32 rename/symlink primitives.
if(WIN32)
    list(APPEND PLATFORM_SOURCES src/platform/update_windows.c)
else()
    list(APPEND PLATFORM_SOURCES src/platform/update_posix.c)
    if(APPLE)
        list(APPEND PLATFORM_SOURCES src/platform/update_macos.c)
    endif()
endif()

set(UTILS_SOURCES
    src/utils/config.c
    src/utils/config_toml.c
    src/utils/format.c
    src/utils/i18n.c
    src/utils/log.c
    src/utils/notify.c
    src/utils/path.c
    src/utils/redact.c
    src/utils/url.c
)

set(ENGINE_SOURCES
    src/engine/dash.c
    src/engine/engine_runner.c
    src/engine/hls.c
    src/engine/youtube_sabr.c
    src/engine/youtube_download.c
    src/engine/youtube_transfer.c
    src/engine/segmenter.c
    src/engine/worker_pool.c
    src/engine/finalize.c
)

set(CORE_SOURCES
    src/core/queue_manager.c
    src/core/scheduler.c
)

set(PERSISTENCE_SOURCES
    src/persistence/db.c
    src/persistence/export.c
)

set(UPDATE_SOURCES
    src/update/version.c
    src/update/manifest.c
    src/update/checker.c
    src/update/policy.c
    src/update/state.c
    src/update/apply.c
    src/update/service.c
    src/update/helper.c
)

# Core library – shared code (no main)
add_library(downloadmgr_core STATIC
    ${PLATFORM_SOURCES}
    ${UTILS_SOURCES}
    ${ENGINE_SOURCES}
    ${CORE_SOURCES}
    ${PERSISTENCE_SOURCES}
    ${UPDATE_SOURCES}
)
downloadmgr_enable_warnings(downloadmgr_core)
downloadmgr_enable_sanitizer(downloadmgr_core)

# Optional Ed25519 public key (64 hex characters) for signed update manifests.
# Release builds set this so `cdm update download` can verify asset signatures.
set(DOWNLOADMGR_UPDATE_PUBLIC_KEY_HEX "" CACHE STRING
    "Ed25519 public key (64 hex chars) used to verify update signatures")
if(DOWNLOADMGR_UPDATE_PUBLIC_KEY_HEX)
    target_compile_definitions(downloadmgr_core PRIVATE
        CDM_UPDATE_PUBLIC_KEY_HEX="${DOWNLOADMGR_UPDATE_PUBLIC_KEY_HEX}")
endif()
if(BUILD_TESTING)
    # Deterministic failure points for the apply/rollback crash tests.
    target_compile_definitions(downloadmgr_core PRIVATE
        CDM_ENABLE_TEST_FAILPOINTS=1)
endif()

target_include_directories(downloadmgr_core PRIVATE src)
find_package(OpenSSL REQUIRED COMPONENTS Crypto)
target_link_libraries(downloadmgr_core PUBLIC PkgConfig::LIBXML2)
if(UNIX)
    target_link_libraries(downloadmgr_core PUBLIC m)
endif()
target_link_libraries(downloadmgr_core PUBLIC
    OpenSSL::Crypto
    cdm_vendor
    cdm_curl
    cdm_sqlite
    PkgConfig::LIBNOTIFY
)
if(DOWNLOADMGR_ENABLE_TRAY AND CMAKE_SYSTEM_NAME STREQUAL "Linux"
   AND TRAY_GIO_FOUND AND TRAY_MENU_FOUND)
    target_compile_definitions(downloadmgr_core PRIVATE CDM_HAVE_TRAY=1)
    target_link_libraries(downloadmgr_core PUBLIC
        PkgConfig::TRAY_GIO PkgConfig::TRAY_MENU)
endif()

if(LIBSECRET_FOUND)
    target_compile_definitions(downloadmgr_core PRIVATE CDM_HAVE_LIBSECRET=1)
    target_link_libraries(downloadmgr_core PUBLIC PkgConfig::LIBSECRET)
endif()

if(APPLE)
    find_library(SECURITY_FRAMEWORK Security REQUIRED)
    find_library(COREFOUNDATION_FRAMEWORK CoreFoundation REQUIRED)
    target_link_libraries(downloadmgr_core PUBLIC
        "${SECURITY_FRAMEWORK}" "${COREFOUNDATION_FRAMEWORK}")
endif()

if(WIN32)
    target_link_libraries(downloadmgr_core PUBLIC
        ws2_32 comdlg32 ole32 shell32 advapi32)
elseif(UNIX)
    target_link_libraries(downloadmgr_core PUBLIC pthread)
endif()

# Portable font embedding: no shell, xxd, Python, or runtime file lookup.
set(GUI_FONT_HEADER "${CMAKE_CURRENT_BINARY_DIR}/generated/gui_font_data.h")
file(MAKE_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}/generated")
# The update service reads the generated product version, so the core library
# needs the generated include directory in addition to the cdm executable.
target_include_directories(downloadmgr_core PRIVATE
    "${CMAKE_CURRENT_BINARY_DIR}/generated")
add_custom_command(
    OUTPUT "${GUI_FONT_HEADER}"
    COMMAND "${CMAKE_COMMAND}"
        "-DINPUT=${CMAKE_CURRENT_SOURCE_DIR}/assets/fonts/LiberationSans-Regular.ttf"
        "-DOUTPUT=${GUI_FONT_HEADER}"
        "-DINPUT_BOLD=${CMAKE_CURRENT_SOURCE_DIR}/assets/fonts/LiberationSans-Bold.ttf"
        -P "${CMAKE_CURRENT_SOURCE_DIR}/cmake/EmbedFont.cmake"
    DEPENDS assets/fonts/LiberationSans-Regular.ttf
            assets/fonts/LiberationSans-Bold.ttf cmake/EmbedFont.cmake
    VERBATIM
)

# Main executable (CLI / daemon / browser popup).
# The desktop UI lives in cdm-gui; the remaining SDL/Nuklear code renders only
# the browser download confirmation popup.
add_executable(cdm
    "${GUI_FONT_HEADER}"
    src/main.c
    src/cli/cli.c
    src/gui/gui_backend_sdl.c
    src/gui/browser_popup.c
    src/native_host/browser_install.c
    src/daemon/daemon.c
)
downloadmgr_enable_warnings(cdm)
downloadmgr_enable_sanitizer(cdm)

target_include_directories(cdm PRIVATE
    "${CMAKE_CURRENT_BINARY_DIR}/generated"
    src
    src/vendor
)

target_link_libraries(cdm PRIVATE
    downloadmgr_core
    PkgConfig::SDL2
    PkgConfig::EPOXY
    OpenGL::GL
)
if(CMAKE_SYSTEM_NAME STREQUAL "Linux")
    target_link_libraries(cdm PRIVATE PkgConfig::GIO)
endif()
if(UNIX)
    target_link_libraries(cdm PRIVATE m)
endif()

# Rust/GPUI frontend. `cdm gui` execs a sibling `cdm-gui` binary; there is no
# C desktop fallback. Keep this opt-in so the daemon/CLI-only build still works
# without a cargo toolchain, and install `cdm-gui` separately when disabled.
option(DOWNLOADMGR_BUILD_RUST_GUI
       "Build the Rust/GPUI frontend (cdm-gui) with cargo" OFF)
if(DOWNLOADMGR_BUILD_RUST_GUI)
    find_program(CARGO_EXECUTABLE cargo REQUIRED)
    set(CDM_GUI_BINARY "${CMAKE_CURRENT_BINARY_DIR}/cdm-gui")
    add_custom_target(cdm_gui ALL
        COMMAND "${CMAKE_COMMAND}"
                "-DCARGO_EXECUTABLE=${CARGO_EXECUTABLE}"
                "-DMANIFEST=${CMAKE_CURRENT_SOURCE_DIR}/cdm-gui/Cargo.toml"
                "-DSOURCE_BINARY=${CMAKE_CURRENT_SOURCE_DIR}/cdm-gui/target/release/cdm-gui"
                "-DDESTINATION=${CDM_GUI_BINARY}"
                "-DLOG_DIR=${CMAKE_CURRENT_BINARY_DIR}"
                -P "${CMAKE_CURRENT_SOURCE_DIR}/cmake/BuildRustGui.cmake"
        COMMENT "Building Rust/GPUI frontend (cdm-gui)"
        VERBATIM
    )
    install(PROGRAMS "${CDM_GUI_BINARY}" DESTINATION ${CMAKE_INSTALL_BINDIR})
endif()

# Browser native host executable
add_executable(cdm_native_host
    src/native_host/main_host.c
)
downloadmgr_enable_warnings(cdm_native_host)
downloadmgr_enable_sanitizer(cdm_native_host)
target_include_directories(cdm_native_host PRIVATE
    "${CMAKE_CURRENT_BINARY_DIR}/generated")

target_link_libraries(cdm_native_host PRIVATE downloadmgr_core)

add_custom_target(browser_extension_validate ALL
    COMMAND "${CMAKE_COMMAND}" "-DROOT=${CMAKE_CURRENT_SOURCE_DIR}"
            -P "${CMAKE_CURRENT_SOURCE_DIR}/cmake/ValidateBrowserExtensions.cmake"
    DEPENDS browser/chromium/manifest.json browser/chromium/service_worker.js
            browser/firefox/manifest.json browser/firefox/background.js
            browser/chromium/filters.js browser/firefox/filters.js
            browser/chromium/options.js browser/firefox/options.js
            browser/chromium/media_overlay.js browser/firefox/media_overlay.js
            browser/chromium/youtube_probe.js browser/firefox/youtube_probe.js
            browser/chromium/youtube_sabr_capture.js
            browser/firefox/youtube_sabr_capture.js
            browser/chromium/background.js browser/firefox/background.js
            browser/chromium/media_manifest.js browser/firefox/media_manifest.js
            browser/chromium/popup.html browser/firefox/popup.html
            browser/chromium/popup.js browser/firefox/popup.js
            browser/chromium/popup.css browser/firefox/popup.css
    VERBATIM
)

find_package(Python3 COMPONENTS Interpreter REQUIRED)
set(_browser_bundle_dir "${CMAKE_CURRENT_BINARY_DIR}/browser")
foreach(_browser IN ITEMS chromium firefox)
    set(_browser_zip "${_browser_bundle_dir}/cdm-${_browser}.zip")
    if(_browser STREQUAL "chromium")
        set(_browser_script service_worker.js)
    else()
        set(_browser_script background.js)
    endif()
    add_custom_command(OUTPUT "${_browser_zip}"
        COMMAND "${Python3_EXECUTABLE}"
                "${CMAKE_CURRENT_SOURCE_DIR}/cmake/BundleBrowserExtension.py"
                "${CMAKE_CURRENT_SOURCE_DIR}/browser/${_browser}"
                "${_browser_zip}"
        DEPENDS browser/${_browser}/manifest.json
                browser/${_browser}/${_browser_script}
                browser/${_browser}/README.md
                browser/${_browser}/options.html
                browser/${_browser}/filters.js
                browser/${_browser}/options.js
                browser/${_browser}/media_overlay.js
                browser/${_browser}/youtube_probe.js
                browser/${_browser}/youtube_sabr_capture.js
                browser/${_browser}/background.js
                browser/${_browser}/media_manifest.js
                browser/${_browser}/popup.html
                browser/${_browser}/popup.js
                browser/${_browser}/popup.css
                cmake/BundleBrowserExtension.py
        VERBATIM
    )
    list(APPEND _browser_bundles "${_browser_zip}")
    install(DIRECTORY "browser/${_browser}"
            DESTINATION "${CMAKE_INSTALL_DATADIR}/cdm/browser")
endforeach()
add_custom_target(browser_extension_bundle ALL DEPENDS ${_browser_bundles})
add_dependencies(browser_extension_bundle browser_extension_validate)

if(BUILD_TESTING)
    add_subdirectory(tests)
    add_executable(test_hls tests/test_hls.c)
    add_executable(test_dash tests/test_dash.c)
    downloadmgr_enable_warnings(test_dash)
    downloadmgr_enable_sanitizer(test_dash)
    target_link_libraries(test_dash PRIVATE downloadmgr_core PkgConfig::CRITERION)
    add_test(NAME test_dash COMMAND test_dash)
    downloadmgr_enable_warnings(test_hls)
    downloadmgr_enable_sanitizer(test_hls)
    target_link_libraries(test_hls PRIVATE downloadmgr_core PkgConfig::CRITERION)
    add_test(NAME test_hls COMMAND test_hls)
    find_package(Python3 COMPONENTS Interpreter)
    if(UNIX AND NOT WIN32 AND Python3_Interpreter_FOUND)
        add_executable(hls_download_driver tests/hls_download_driver.c)
        downloadmgr_enable_warnings(hls_download_driver)
        downloadmgr_enable_sanitizer(hls_download_driver)
        target_link_libraries(hls_download_driver PRIVATE downloadmgr_core)
        add_test(NAME test_dash_download COMMAND ${Python3_EXECUTABLE} -B
                 ${CMAKE_SOURCE_DIR}/tests/test_dash_download.py
                 $<TARGET_FILE:hls_download_driver>)
        add_test(NAME test_hls_download COMMAND ${Python3_EXECUTABLE} -B
                 ${CMAKE_SOURCE_DIR}/tests/test_hls_download.py
                 $<TARGET_FILE:hls_download_driver>)
    endif()
endif()

install(TARGETS cdm cdm_native_host
    RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR}
)
install(FILES ${_browser_bundles}
        DESTINATION "${CMAKE_INSTALL_DATADIR}/cdm/browser")
install(DIRECTORY resources/native-messaging/
        DESTINATION "${CMAKE_INSTALL_DATADIR}/cdm/browser/manifests")
install(FILES docs/browser-integration.md
        DESTINATION "${CMAKE_INSTALL_DATADIR}/doc/cdm")
install(FILES docs/daemon-autostart.md
        DESTINATION "${CMAKE_INSTALL_DATADIR}/doc/cdm")
install(FILES resources/cdm.desktop
    DESTINATION ${CMAKE_INSTALL_DATADIR}/applications
)
install(FILES resources/cdm.svg
    DESTINATION ${CMAKE_INSTALL_DATADIR}/icons/hicolor/scalable/apps
    RENAME cdm.svg
)
set(CDM_INSTALL_EXECUTABLE "${CMAKE_INSTALL_FULL_BINDIR}/cdm")
configure_file(resources/autostart/cdm-daemon.desktop.in
    "${CMAKE_CURRENT_BINARY_DIR}/cdm-daemon.desktop" @ONLY)
install(FILES "${CMAKE_CURRENT_BINARY_DIR}/cdm-daemon.desktop"
    DESTINATION /etc/xdg/autostart)

# CPack – DEB + RPM
set(CPACK_PACKAGE_NAME "cdm")
set(CPACK_PACKAGE_VENDOR "Core Download Manager")
set(CPACK_PACKAGE_DESCRIPTION_SUMMARY "Core Download Manager")
set(CPACK_PACKAGE_DESCRIPTION
    "Core Download Manager (cdm) is a segmented download manager with a Rust/GPUI desktop client, a CLI, a resident daemon, and optional Chromium/Firefox browser integration.")
set(CPACK_PACKAGE_CONTACT "Core Download Manager maintainers")
set(CPACK_PACKAGE_HOMEPAGE_URL "https://github.com/opu-hossain/cdm")

# Version service: scripts/version.py is the only reader of .release.toml.
# It generates the C header used by `cdm --version` and `cdm doctor`.
set(CDM_VERSION_SCRIPT "${CMAKE_CURRENT_SOURCE_DIR}/scripts/version.py")
set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS
    "${CMAKE_CURRENT_SOURCE_DIR}/.release.toml"
    "${CDM_VERSION_SCRIPT}")

execute_process(
    COMMAND "${Python3_EXECUTABLE}" "${CDM_VERSION_SCRIPT}" show
    OUTPUT_VARIABLE _release_output
    RESULT_VARIABLE _release_status
    OUTPUT_STRIP_TRAILING_WHITESPACE
)
if(NOT _release_status EQUAL 0)
    message(FATAL_ERROR "scripts/version.py failed to resolve .release.toml")
endif()

string(REPLACE "\n" ";" _release_lines "${_release_output}")
foreach(_line IN LISTS _release_lines)
    if(_line MATCHES "^([a-z_]+)=(.*)$")
        set(_release_${CMAKE_MATCH_1} "${CMAKE_MATCH_2}")
    endif()
endforeach()

if(NOT DEFINED _release_product OR NOT DEFINED _release_package)
    message(FATAL_ERROR "scripts/version.py returned incomplete version data")
endif()

set(DOWNLOADMGR_VERSION "${_release_product}")

set(CDM_VERSION_HEADER "${CMAKE_CURRENT_BINARY_DIR}/generated/cdm_version.h")
add_custom_command(
    OUTPUT "${CDM_VERSION_HEADER}"
    COMMAND "${Python3_EXECUTABLE}" "${CDM_VERSION_SCRIPT}"
            emit-c "${CDM_VERSION_HEADER}"
    DEPENDS "${CDM_VERSION_SCRIPT}" "${CMAKE_CURRENT_SOURCE_DIR}/.release.toml"
    VERBATIM
)
target_sources(cdm PRIVATE "${CDM_VERSION_HEADER}")
# The update service and IPC status handlers are part of downloadmgr_core.
target_sources(downloadmgr_core PRIVATE "${CDM_VERSION_HEADER}")

# Split base version into MAJOR/MINOR/PATCH for CPack (some generators need them).
string(REPLACE "." ";" _ver_parts "${_release_version}")
list(LENGTH _ver_parts _ver_count)
if(_ver_count EQUAL 3)
    list(GET _ver_parts 0 CPACK_PACKAGE_VERSION_MAJOR)
    list(GET _ver_parts 1 CPACK_PACKAGE_VERSION_MINOR)
    list(GET _ver_parts 2 CPACK_PACKAGE_VERSION_PATCH)
else()
    set(CPACK_PACKAGE_VERSION_MAJOR "${_release_version}")
endif()

set(CPACK_PACKAGE_VERSION "${_release_package}")

# Product versions already use "-"; keep the CPack file name shell-friendly.
set(CPACK_PACKAGE_FILE_NAME
    "${CPACK_PACKAGE_NAME}-${_release_product}-Linux")

message(STATUS "Release channel: ${_release_channel}")
message(STATUS "Release version: ${DOWNLOADMGR_VERSION}")
message(STATUS "Package version: ${CPACK_PACKAGE_VERSION}")
message(STATUS "Extension version: ${_release_extension}")
message(STATUS "Package file name: ${CPACK_PACKAGE_FILE_NAME}")

# Generators are selectable via -DCPACK_GENERATOR=DEB / RPM
set(CPACK_GENERATOR "DEB;RPM")
set(CPACK_SET_DESTDIR ON)
set(CPACK_PACKAGE_RELOCATABLE OFF)

# Debian.
# libcurl4t64 on Ubuntu 24.04+; libcurl4 on older. SHLIBDEPS picks the right
# one automatically, so we only list the GUI libs here as a floor.
set(CPACK_DEBIAN_PACKAGE_DEPENDS "libnotify4, libsdl2-2.0-0, libepoxy0, libgl1, libglib2.0-0 | libglib2.0-0t64")
set(CPACK_DEBIAN_PACKAGE_SECTION "net")
set(CPACK_DEBIAN_PACKAGE_PRIORITY "optional")
set(CPACK_DEBIAN_PACKAGE_SHLIBDEPS ON)

# Map CMake's processor name onto Debian's architecture names instead of
# hard-coding amd64, so arm64 and 32-bit package builds are labelled correctly.
if(CMAKE_SYSTEM_PROCESSOR MATCHES "^(x86_64|AMD64|amd64)$")
    set(CPACK_DEBIAN_PACKAGE_ARCHITECTURE "amd64")
elseif(CMAKE_SYSTEM_PROCESSOR MATCHES "^(aarch64|arm64)$")
    set(CPACK_DEBIAN_PACKAGE_ARCHITECTURE "arm64")
elseif(CMAKE_SYSTEM_PROCESSOR MATCHES "^(armv7l|armv6l|armhf)$")
    set(CPACK_DEBIAN_PACKAGE_ARCHITECTURE "armhf")
elseif(CMAKE_SYSTEM_PROCESSOR MATCHES "^(i[3-6]86|x86)$")
    set(CPACK_DEBIAN_PACKAGE_ARCHITECTURE "i386")
else()
    set(CPACK_DEBIAN_PACKAGE_ARCHITECTURE "${CMAKE_SYSTEM_PROCESSOR}")
endif()
set(CPACK_DEBIAN_PACKAGE_HOMEPAGE "https://github.com/opu-hossain/cdm")
set(CPACK_DEBIAN_PACKAGE_DESCRIPTION "${CPACK_PACKAGE_DESCRIPTION}")
set(CPACK_DEBIAN_PACKAGE_CONTROL_EXTRA
    "${CMAKE_CURRENT_SOURCE_DIR}/packaging/deb/conffiles"
    "${CMAKE_CURRENT_SOURCE_DIR}/packaging/deb/postinst")

# RPM.
set(CPACK_RPM_PACKAGE_LICENSE "MIT")
set(CPACK_RPM_PACKAGE_GROUP "Applications/Internet")
set(CPACK_RPM_PACKAGE_REQUIRES "libnotify, SDL2, libepoxy, mesa-libGL, glib2")
set(CPACK_RPM_PACKAGE_RELEASE 1)
set(CPACK_RPM_PACKAGE_AUTOREQ ON)
set(CPACK_RPM_PACKAGE_SUMMARY "Core Download Manager")
set(CPACK_RPM_POST_INSTALL_SCRIPT_FILE
    "${CMAKE_CURRENT_SOURCE_DIR}/packaging/rpm/postinstall.sh")
set(CPACK_RPM_USER_FILELIST
    "%config(noreplace) /etc/xdg/autostart/cdm-daemon.desktop")

include(CPack)
