# Build the Rust/GPUI desktop client.
#
# Cargo occasionally links a fresh `wayland-backend` build before the native
# log shim from its build script is recorded in the crate metadata. The result
# is an undefined `wl_log_trampoline_to_rust_client` symbol under ld.lld (seen
# in Arch packaging). Rebuild wayland-backend serially after the first attempt
# so the shim is picked up, then report a real failure if it still fails.
#
# Arguments:
#   CARGO_EXECUTABLE  cargo binary
#   MANIFEST          path to cdm-gui/Cargo.toml
#   SOURCE_BINARY     cargo output binary
#   DESTINATION       path to copy the binary to
#   LOG_DIR           directory for first/second attempt logs

foreach(required CARGO_EXECUTABLE MANIFEST SOURCE_BINARY DESTINATION LOG_DIR)
    if(NOT DEFINED ${required} OR "${${required}}" STREQUAL "")
        message(FATAL_ERROR "BuildRustGui.cmake: ${required} is required")
    endif()
endforeach()

function(cdm_run_cargo result_var)
    set(_jobs_args)
    if(ARGC GREATER 1)
        set(_jobs_args --jobs "${ARGV1}")
    endif()
    execute_process(
        COMMAND "${CARGO_EXECUTABLE}" build --release --locked ${_jobs_args}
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

cdm_run_cargo(first_result)
if(NOT first_result EQUAL 0)
    message(STATUS "Retrying cargo build once (Wayland link-shim workaround)")
    # `cargo clean -p` does not remove dependency artifacts, so delete the
    # wayland-backend output and fingerprints directly and let cargo rebuild
    # them from the cached build-script output.
    get_filename_component(_profile_dir "${SOURCE_BINARY}" DIRECTORY)
    file(REMOVE_RECURSE "${_profile_dir}/build/wayland-backend")
    file(GLOB _wayland_artifacts
        "${_profile_dir}/deps/*wayland_backend*"
        "${_profile_dir}/.fingerprint/wayland-backend-*")
    if(_wayland_artifacts)
        file(REMOVE_RECURSE ${_wayland_artifacts})
    endif()
    cdm_run_cargo(second_result 1)
    if(NOT second_result EQUAL 0)
        message(FATAL_ERROR "Rust GUI build failed after retry")
    endif()
endif()

execute_process(
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different
            "${SOURCE_BINARY}" "${DESTINATION}"
    RESULT_VARIABLE copy_result
)
if(NOT copy_result EQUAL 0)
    message(FATAL_ERROR "Could not copy ${SOURCE_BINARY} to ${DESTINATION}")
endif()
