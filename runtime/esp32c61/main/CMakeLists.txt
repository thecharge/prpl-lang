# ESP-IDF inspects component dependencies in a separate CMake process first.
idf_build_get_property(prpl_panel PRPL_PANEL)
if(prpl_panel)
    set(prpl_src "panel_app.c" "panel.c")
    set(prpl_drivers esp_driver_spi esp_driver_gpio)
else()
    set(prpl_src "app.c" "telemetry.c")
endif()
idf_component_register(SRCS "console_port.c" ${prpl_src}
                       INCLUDE_DIRS "${CMAKE_BINARY_DIR}/prpl"
                       PRIV_REQUIRES esp_driver_uart esp_timer esp_psram esp_app_format esp_hw_support ${prpl_drivers})
set(prpl_object "${CMAKE_BINARY_DIR}/prpl/console.o")
set_source_files_properties("${prpl_object}" PROPERTIES EXTERNAL_OBJECT TRUE)
target_sources(${COMPONENT_LIB} PRIVATE "${prpl_object}")
# ESP-IDF's inline privilege reader returns the unsigned CSR through an int API.
# Treat only the SDK headers as external when checking PRPL's narrowing conversions.
idf_component_get_property(hw_support esp_hw_support COMPONENT_DIR)
target_include_directories(${COMPONENT_LIB} SYSTEM PRIVATE "${hw_support}/include")
target_compile_options(${COMPONENT_LIB} PRIVATE -Wall -Wextra -Wconversion -Werror)
