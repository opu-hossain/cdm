# Build the Rust/GPUI desktop client.
#
# Arch's makepkg enables LTO by default, so CFLAGS contains `-flto`. The `cc`
# crate compiles wayland-backend's C log shim with those flags; the archive then
# holds GCC LTO bitcode that rust-lld (the default linker since Rust 1.90)
# cannot consume, and linking fails with an undefined
# `wl_log_trampoline_to_rust_client`. Cargo does not enable LTO for the Rust
# side of this build, so strip the LTO flags from the C/C++ environment before
# invoking cargo instead of inheriting makepkg's package-wide setting.
#
# Arguments:
#   CARGO_EXECUTABLE  cargo binary
#   MANIFEST          path to cdm-gui/Cargo.toml
#   SOURCE_BINARY     cargo output binary
#   DESTINATION       path to copy the binary to
#   LOG_DIR           directory for cargo logs

foreach(required CARGO_EXECUTABLE MANIFEST SOURCE_BINARY DESTINATION LOG_DIR)
    if(NOT DEFINED ${required} OR "${${required}}" STREQUAL "")
        message(FATAL_ERROR "BuildRustGui.cmake: ${required} is required")
    endif()
endforeach()

function(cdm_strip_lto var)
    if(DEFINED ENV{${var}})
        string(REGEX REPLACE "(^| )-flto[^ ]*( |$)" " " _flags "$ENV{${var}}")
        set(ENV{${var}} "${_flags}")
    endif()
endfunction()

cdm_strip_lto(CFLAGS)
cdm_strip_lto(CXXFLAGS)

function(cdm_run_cargo result_var)
    execute_process(
        COMMAND "${CARGO_EXECUTABLE}" build --release --locked
                --manifest-path "${MANIFEST}"
        RESULT_VARIABLE result
        OUTPUT_FILE "${LOG_DIR}/cargo-gui.log"
        ERROR_FILE "${LOG_DIR}/cargo-gui.err"
    )
    if(NOT result EQUAL 0)
        message(STATUS "cargo build failed; output follows")
        if(EXISTS "${LOG_DIR}/cargo-gui.err")
            file(READ "${LOG_DIR}/cargo-gui.err" error_text)
            message(STATUS "${error_text}")
        endif()
        if(EXISTS "${LOG_DIR}/cargo-gui.log")
            file(READ "${LOG_DIR}/cargo-gui.log" output_text)
            message(STATUS "${output_text}")
        endif()
    endif()
    set(${result_var} "${result}" PARENT_SCOPE)
endfunction()

cdm_run_cargo(build_result)
if(NOT build_result EQUAL 0)
    message(FATAL_ERROR "Rust GUI build failed")
endif()

execute_process(
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different
            "${SOURCE_BINARY}" "${DESTINATION}"
    RESULT_VARIABLE copy_result
)
if(NOT copy_result EQUAL 0)
    message(FATAL_ERROR "Could not copy ${SOURCE_BINARY} to ${DESTINATION}")
endif()
