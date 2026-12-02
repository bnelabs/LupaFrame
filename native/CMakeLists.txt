cmake_minimum_required(VERSION 3.26)
project(LupaFrame LANGUAGES CXX OBJCXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_OBJCXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_OBJCXX_STANDARD_REQUIRED ON)

find_package(VTK 9.6 REQUIRED COMPONENTS ImagingCore)
set(FILAMENT_ROOT "" CACHE PATH "Filament macOS release SDK")
set(LUPA_RUST_LIBRARY "" CACHE FILEPATH "Path to the Rust case static library")
set(LUPA_REFERENCE_CASES_DIR "" CACHE PATH "Path to the registered meningioma review package")
set(VTK_SOURCE_LICENSE "${CMAKE_CURRENT_SOURCE_DIR}/../target/native-deps/vtk-src/Copyright.txt"
    CACHE FILEPATH "VTK copyright notice")
if(NOT EXISTS "${FILAMENT_ROOT}/include/filament/Engine.h" OR NOT EXISTS "${LUPA_RUST_LIBRARY}")
    message(FATAL_ERROR "Run tools/build-native.sh from the repository.")
endif()

set(filament_libraries)
foreach(component filament backend filabridge filaflat filamat geometry shaders utils
                  ktxreader image bluegl bluevk smol-v abseil mikktspace zstd perfetto stb)
    find_library(filament_${component} NAMES ${component} PATHS "${FILAMENT_ROOT}/lib/arm64"
        "${FILAMENT_ROOT}/lib/x86_64" NO_DEFAULT_PATH REQUIRED)
    list(APPEND filament_libraries ${filament_${component}})
endforeach()

set(compiled_materials)
foreach(name tissue section ghost photograph portrait reveal specimen)
    set(output "${CMAKE_CURRENT_BINARY_DIR}/materials/${name}.filamat")
    add_custom_command(OUTPUT "${output}"
        COMMAND ${CMAKE_COMMAND} -E make_directory "${CMAKE_CURRENT_BINARY_DIR}/materials"
        COMMAND "${FILAMENT_ROOT}/bin/matc" -p desktop -a metal -o "${output}"
                "${CMAKE_CURRENT_SOURCE_DIR}/materials/${name}.mat"
        DEPENDS "materials/${name}.mat" VERBATIM)
    list(APPEND compiled_materials "${output}")
endforeach()

add_executable(lupa_studio_light StudioLight.cpp)
set(studio "${CMAKE_CURRENT_BINARY_DIR}/studio")
add_custom_command(OUTPUT "${studio}/studio_ibl.ktx"
    COMMAND ${CMAKE_COMMAND} -E make_directory "${studio}"
    COMMAND lupa_studio_light "${studio}/studio.hdr"
    COMMAND "${FILAMENT_ROOT}/bin/cmgen" --quiet --format=ktx --size=128 --deploy=${studio} "${studio}/studio.hdr"
    DEPENDS lupa_studio_light VERBATIM)
add_custom_target(lupa_materials DEPENDS ${compiled_materials} "${studio}/studio_ibl.ktx")

set(icon_source "${CMAKE_CURRENT_SOURCE_DIR}/assets/lupaframe-icon.svg")
set(icon_set "${CMAKE_CURRENT_BINARY_DIR}/LupaFrame.iconset")
set(app_icon "${CMAKE_CURRENT_BINARY_DIR}/LupaFrame.icns")
set(icon_commands)
foreach(size 16 32 128 256 512)
    math(EXPR retina "${size} * 2")
    list(APPEND icon_commands
        COMMAND /usr/bin/sips -s format png -z ${size} ${size} "${icon_source}"
            --out "${icon_set}/icon_${size}x${size}.png"
        COMMAND /usr/bin/sips -s format png -z ${retina} ${retina} "${icon_source}"
            --out "${icon_set}/icon_${size}x${size}@2x.png")
endforeach()
add_custom_command(OUTPUT "${app_icon}"
    COMMAND ${CMAKE_COMMAND} -E make_directory "${icon_set}"
    ${icon_commands}
    COMMAND /usr/bin/iconutil -c icns -o "${app_icon}" "${icon_set}"
    DEPENDS "${icon_source}" VERBATIM)
set_source_files_properties("${app_icon}" PROPERTIES MACOSX_PACKAGE_LOCATION Resources)

add_executable(LupaFrame MACOSX_BUNDLE MacMain.mm AnatomyView.cpp CaseData.cpp Walkthrough.cpp Reference.cpp
    BodyAtlas.cpp PhotoAtlas.cpp Portrait.cpp Benchmark.cpp ProcedureScene.cpp ProcedureWindow.mm ProcedureLibrary.mm
    ContourReview.mm CaseReviewCheck.mm "${app_icon}")
add_dependencies(LupaFrame lupa_materials)
target_include_directories(LupaFrame SYSTEM PRIVATE "${FILAMENT_ROOT}/include")
target_compile_options(LupaFrame PRIVATE $<$<COMPILE_LANGUAGE:OBJCXX>:-fobjc-arc>)
target_link_libraries(LupaFrame PRIVATE "${LUPA_RUST_LIBRARY}" VTK::ImagingCore ${filament_libraries})
foreach(framework Cocoa AVFoundation AVKit CoreMedia QuartzCore Metal MetalKit CoreVideo CoreGraphics ImageIO IOKit OpenGL Security SystemConfiguration Accelerate)
    find_library(LUPA_${framework} NAMES ${framework} REQUIRED)
    target_link_libraries(LupaFrame PRIVATE ${LUPA_${framework}})
endforeach()
target_link_options(LupaFrame PRIVATE "LINKER:-dead_strip")
set_target_properties(LupaFrame PROPERTIES MACOSX_BUNDLE_BUNDLE_NAME LupaFrame
    MACOSX_BUNDLE_ICON_FILE LupaFrame.icns
    MACOSX_BUNDLE_GUI_IDENTIFIER org.lupaframe.consult MACOSX_BUNDLE_SHORT_VERSION_STRING 0.1)

set(resources "$<TARGET_BUNDLE_CONTENT_DIR:LupaFrame>/Resources")
set(meningioma_film "${CMAKE_CURRENT_SOURCE_DIR}/assets/meningioma-resection.mp4")
file(GLOB_RECURSE demo_files CONFIGURE_DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/../web/case/*"
    "${CMAKE_CURRENT_SOURCE_DIR}/../web/atlas/*" "${CMAKE_CURRENT_SOURCE_DIR}/assets/cortex/*"
    "${CMAKE_CURRENT_SOURCE_DIR}/assets/body/*" "${CMAKE_CURRENT_SOURCE_DIR}/assets/photographs/*"
    "${CMAKE_CURRENT_SOURCE_DIR}/assets/portrait/*" "${CMAKE_CURRENT_SOURCE_DIR}/assets/procedure/*")
set_property(TARGET LupaFrame APPEND PROPERTY LINK_DEPENDS ${compiled_materials} ${demo_files}
    "${studio}/studio_ibl.ktx" "${meningioma_film}" "${CMAKE_CURRENT_SOURCE_DIR}/../docs/data-sources.md")
add_custom_command(TARGET LupaFrame POST_BUILD
    COMMAND ${CMAKE_COMMAND} -E make_directory "${resources}"
    COMMAND ${CMAKE_COMMAND} -E copy_if_different ${compiled_materials} "${resources}"
    COMMAND ${CMAKE_COMMAND} -E copy_if_different "${studio}/studio_ibl.ktx" "${resources}"
    COMMAND ${CMAKE_COMMAND} -E copy_if_different "${meningioma_film}" "${resources}"
    COMMAND ${CMAKE_COMMAND} -E copy_directory "${CMAKE_CURRENT_SOURCE_DIR}/../web/case" "${resources}/case"
    COMMAND ${CMAKE_COMMAND} -E copy_directory "${CMAKE_CURRENT_SOURCE_DIR}/../web/atlas" "${resources}/atlas"
    COMMAND ${CMAKE_COMMAND} -E copy_directory "${CMAKE_CURRENT_SOURCE_DIR}/assets/cortex" "${resources}/cortex"
    COMMAND ${CMAKE_COMMAND} -E copy_directory "${CMAKE_CURRENT_SOURCE_DIR}/assets/body" "${resources}/body"
    COMMAND ${CMAKE_COMMAND} -E copy_directory "${CMAKE_CURRENT_SOURCE_DIR}/assets/photographs" "${resources}/photographs"
    COMMAND ${CMAKE_COMMAND} -E copy_directory "${CMAKE_CURRENT_SOURCE_DIR}/assets/portrait" "${resources}/portrait"
    COMMAND ${CMAKE_COMMAND} -E copy_directory "${CMAKE_CURRENT_SOURCE_DIR}/assets/procedure" "${resources}/procedure"
    COMMAND ${CMAKE_COMMAND} -E copy_if_different "${FILAMENT_ROOT}/LICENSE" "${resources}/Filament-LICENSE.txt"
    COMMAND ${CMAKE_COMMAND} -E copy_if_different "${VTK_SOURCE_LICENSE}" "${resources}/VTK-Copyright.txt"
    COMMAND ${CMAKE_COMMAND} -E copy_if_different "${CMAKE_CURRENT_SOURCE_DIR}/../docs/data-sources.md"
            "${resources}/data-sources.md"
    VERBATIM)

if(LUPA_REFERENCE_CASES_DIR)
    target_compile_definitions(LupaFrame PRIVATE LUPA_BUNDLED_REFERENCE_CASES)
    foreach(case_id remind-017 sub-olf01)
        set(case_directory "${LUPA_REFERENCE_CASES_DIR}/${case_id}")
        set(review_film "${case_directory}/review.mov")
        set(unused_review "review.mp4")
        if(NOT EXISTS "${review_film}")
            set(review_film "${case_directory}/review.mp4")
            set(unused_review "review.mov")
        endif()
        set(case_files "${case_directory}/case.lfcase" "${review_film}")
        set(case_resources "${resources}/reference-cases/${case_id}")
        set(unused_assets "${case_resources}/${unused_review}")
        file(GLOB followup_scan CONFIGURE_DEPENDS "${case_directory}/followup.lfmri.gz")
        if(followup_scan)
            list(APPEND case_files "${followup_scan}")
        else()
            list(APPEND unused_assets "${case_resources}/followup.lfmri.gz")
        endif()
        if(case_id STREQUAL "remind-017")
            list(APPEND case_files "${case_directory}/rim-4k.mp4")
            file(GLOB first_rim CONFIGURE_DEPENDS "${case_directory}/rim-first-4k.mp4")
            if(first_rim)
                list(APPEND case_files "${first_rim}")
            else()
                list(APPEND unused_assets "${case_resources}/rim-first-4k.mp4")
            endif()
        endif()
        foreach(case_file IN LISTS case_files)
            if(NOT EXISTS "${case_file}")
                message(FATAL_ERROR "Registered meningioma case asset is missing: ${case_file}")
            endif()
        endforeach()
        set_property(TARGET LupaFrame APPEND PROPERTY LINK_DEPENDS ${case_files})
        add_custom_command(TARGET LupaFrame POST_BUILD
            COMMAND ${CMAKE_COMMAND} -E make_directory "${case_resources}"
            COMMAND ${CMAKE_COMMAND} -E copy_if_different ${case_files} "${case_resources}"
            COMMAND ${CMAKE_COMMAND} -E rm -f ${unused_assets}
            VERBATIM)
    endforeach()
endif()
