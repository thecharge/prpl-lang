cmake_minimum_required(VERSION 3.22)

if(NOT IDF_TARGET STREQUAL "esp32c61")
    message(FATAL_ERROR "The DevKitC-1 N8R2 console requires IDF_TARGET=esp32c61")
endif()
include($ENV{IDF_PATH}/tools/cmake/project.cmake)
idf_build_set_property(MINIMAL_BUILD ON)
idf_build_set_property(PRPL_PANEL "${PRPL_PANEL}")
project(prpl_console)

idf_build_get_property(prpl_idf_version IDF_VER)
if(NOT prpl_idf_version STREQUAL "v6.1.1")
    message(FATAL_ERROR "Use the reviewed ESP-IDF v6.1.1 for this console")
endif()
