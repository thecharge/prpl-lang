# Build Mobile Apps for Android 15 and iOS

This step-by-step guide walks you through building real Android 15 and iOS apps from one PRPL core.
You will compile zero-GC shared libraries, wire native JNI and Swift bridges, and verify layouts with Z3.

Jump to a section:

- [1. Shared PRPL Core and Z3 Layout Proofs](#1-shared-prpl-core-and-z3-layout-proofs)
- [2. Build a Native Android 15 App (JNI, CMake, Kotlin, Compose)](#2-build-a-native-android-15-app-jni-cmake-kotlin-compose)
- [3. Build a Native iOS App (XCFramework, Bridging Header, SwiftUI)](#3-build-a-native-ios-app-xcframework-bridging-header-swiftui)
- [4. Supported Mobile Targets and Verification Checklist](#4-supported-mobile-targets-and-verification-checklist)

## 1. Shared PRPL Core and Z3 Layout Proofs

Both Android and iOS apps share one pure PRPL library.
Every exported function rewinds its arena automatically and returns explicit `prpl_status` codes.

### Step 1: Create `pkg.toml`

Create a package manifest with level 3 verification and zero ambient capabilities.

```toml
[package]
name = "mobile_ffi"
version = "1.0.0"
level = 3
license = "MIT"
description = "Checked shared-ABI mobile core for Android 15 and iOS"

[capabilities]
fs = "none"
net = false
exec = false
env = false
ffi = false
gpu = false
```

### Step 2: Write `main.prpl` with `export fn`, `prpl_view`, and Z3 Proofs

Write pure layout, span-validation, and dot-product functions.
Add Z3 proof blocks to verify portrait and landscape bounds at compile time.

```prpl
@pure
@hot
export fn safe_content_width(viewport_w: int, inset_left: int, inset_right: int): int {
    if viewport_w <= 0 || inset_left < 0 || inset_right < 0 {
        return 0
    }
    let total_inset = inset_left + inset_right
    if total_inset >= viewport_w {
        return 1
    }
    return viewport_w - total_inset
}

@pure
@hot
export fn safe_content_height(viewport_h: int, inset_top: int, inset_bottom: int): int {
    if viewport_h <= 0 || inset_top < 0 || inset_bottom < 0 {
        return 0
    }
    let total_inset = inset_top + inset_bottom
    if total_inset >= viewport_h {
        return 1
    }
    return viewport_h - total_inset
}

@pure
export fn prpl_view_span_valid(offset: int, count: int, stride: int, elem_bytes: int, total_bytes: int): bool {
    if offset < 0 || count < 0 || elem_bytes <= 0 || stride < elem_bytes || total_bytes < 0 {
        return false
    }
    if offset > total_bytes {
        return false
    }
    if count == 0 {
        return true
    }
    if elem_bytes > total_bytes - offset {
        return false
    }
    return count - 1 <= div(total_bytes - offset - elem_bytes, stride)
}

@pure
@hot
@allow_mutation(`local accumulator for checked integer dot product`)
export fn sq8_dot(a: int[], b: int[]): int {
    let n = a.len
    if n != b.len {
        return 0
    }
    let mut acc = 0
    for i in 0..n {
        acc = acc + a[i] * b[i]
    }
    return acc
}

prove `mobile_portrait_safe_area_fits` {
    let w: int = any()
    let left: int = any()
    let right: int = any()
    if w >= 320 && w <= 480 && left >= 0 && left <= 44 && right >= 0 && right <= 44 {
        let cw = safe_content_width(w, left, right)
        assert(cw >= 232 && left + cw + right == w, `horizontal safe area fits`)
    }
}

prove `mobile_vertical_safe_area_fits` {
    let h: int = any()
    let top: int = any()
    let bottom: int = any()
    if h >= 568 && h <= 932 && top >= 0 && top <= 59 && bottom >= 0 && bottom <= 34 {
        let ch = safe_content_height(h, top, bottom)
        assert(ch >= 475 && top + ch + bottom == h, `vertical safe area fits`)
    }
}

export fn main() {
    let w = safe_content_width(412, 16, 16)
    let h = safe_content_height(915, 48, 24)
    let dot = sq8_dot([3, -2, 5, 4], [2, 4, 1, -1])
    print(`mobile_ffi safe={w}x{h} dot={dot}`)
}
```

### Step 3: Check, Prove, and Run Locally

Validate types, run Z3 proofs, and execute the host VM before cross-compiling.

```bash
prpl check main.prpl
prpl prove main.prpl
prpl run --vm main.prpl
```

You can also run the shipped reference package with `prpl test examples/mobile_ffi/`.

## 2. Build a Native Android 15 App (JNI, CMake, Kotlin, Compose)

PRPL cross-compiles directly with your host Android NDK `clang` toolchain.
It emits hardened `-fPIC` shared libraries (`-Wl,-z,relro,-z,now,-z,noexecstack`) and a C11 header.

### Step 1: Set Android NDK Environment Variables

Install Android NDK r26+ and Android SDK Platform 35, then export `ANDROID_NDK_HOME`.

```bash
export ANDROID_NDK_HOME="$HOME/Android/Sdk/ndk/27.0.12077973"
export ANDROID_HOME="$HOME/Android/Sdk"
```

### Step 2: Cross-Compile Shared Libraries for Android ABIs

Build `arm64-v8a` for physical devices and `x86_64` for Android Studio emulators.

```bash
prpl build --shared --target aarch64-linux-android main.prpl \
  -o app/src/main/jniLibs/arm64-v8a/libmobile_ffi.so

prpl build --shared --target x86_64-linux-android main.prpl \
  -o app/src/main/jniLibs/x86_64/libmobile_ffi.so
```

PRPL places the generated header `prpl_mobile_ffi.h` alongside each compiled `.so` artifact.

### Step 3: Inspect the Generated C11 Header (`prpl_mobile_ffi.h`)

Copy `prpl_mobile_ffi.h` into `app/src/main/cpp/include/`.
Every exported symbol uses the versioned `prpl_v1_` prefix and returns a `prpl_status` integer.

```c
#ifndef PRPL_MOBILE_FFI_H
#define PRPL_MOBILE_FFI_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
int32_t prpl_last_error(void);
int32_t prpl_v1_safe_content_width(const void* in_ptr, size_t in_len, void* out_ptr, size_t out_cap);
int32_t prpl_v1_safe_content_height(const void* in_ptr, size_t in_len, void* out_ptr, size_t out_cap);
int32_t prpl_v1_prpl_view_span_valid(const void* in_ptr, size_t in_len, void* out_ptr, size_t out_cap);
#ifdef __cplusplus
}
#endif
#endif /* PRPL_MOBILE_FFI_H */
```

### Step 4: Write the JNI Bridge (`app/src/main/cpp/jni_bridge.c`)

Wrap each `prpl_v1_*` call in a thin JNI function.
Check the returned `prpl_status` code and throw a Java exception if any call fails.

```c
#include <jni.h>
#include <stdint.h>
#include <stdio.h>
#include "include/prpl_mobile_ffi.h"

typedef struct {
    int64_t viewport;
    int64_t inset_a;
    int64_t inset_b;
} SafeAreaArgs;

static void throw_prpl_error(JNIEnv* env, int32_t status) {
    char msg[96];
    int32_t err = prpl_last_error();
    snprintf(msg, sizeof(msg), "PRPL ABI error: status=%d code=%d", status, err);
    jclass ex = (*env)->FindClass(env, "java/lang/IllegalStateException");
    if (ex != NULL) {
        (*env)->ThrowNew(env, ex, msg);
    }
}

JNIEXPORT jint JNICALL
Java_dev_prpl_mobile_ExternalLib_safeContentWidth(
    JNIEnv* env, jclass clazz, jint viewport_w, jint inset_left, jint inset_right
) {
    (void)clazz;
    SafeAreaArgs args = { viewport_w, inset_left, inset_right };
    int64_t result = 0;
    int32_t status = prpl_v1_safe_content_width(&args, sizeof(args), &result, sizeof(result));
    if (status != 0) {
        throw_prpl_error(env, status);
        return 0;
    }
    return (jint)result;
}

JNIEXPORT jint JNICALL
Java_dev_prpl_mobile_ExternalLib_safeContentHeight(
    JNIEnv* env, jclass clazz, jint viewport_h, jint inset_top, jint inset_bottom
) {
    (void)clazz;
    SafeAreaArgs args = { viewport_h, inset_top, inset_bottom };
    int64_t result = 0;
    int32_t status = prpl_v1_safe_content_height(&args, sizeof(args), &result, sizeof(result));
    if (status != 0) {
        throw_prpl_error(env, status);
        return 0;
    }
    return (jint)result;
}
```

### Step 5: Configure `app/src/main/cpp/CMakeLists.txt`

Import the prebuilt `libmobile_ffi.so` for the active ABI and link it into `libprpl_jni.so`.

```cmake
cmake_minimum_required(VERSION 3.22.1)
project(prpl_android_bridge C)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)

add_library(mobile_ffi SHARED IMPORTED)
set_target_properties(mobile_ffi PROPERTIES
    IMPORTED_LOCATION
    "${CMAKE_CURRENT_SOURCE_DIR}/../jniLibs/${ANDROID_ABI}/libmobile_ffi.so"
)

add_library(prpl_jni SHARED jni_bridge.c)
target_include_directories(prpl_jni PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/include")
target_link_libraries(prpl_jni mobile_ffi log)
```

### Step 6: Write Kotlin Bindings (`app/src/main/java/dev/prpl/mobile/ExternalLib.kt`)

Load both native shared libraries in order before calling any `external fun`.

```kotlin
package dev.prpl.mobile

object ExternalLib {
    init {
        System.loadLibrary("mobile_ffi")
        System.loadLibrary("prpl_jni")
    }

    @JvmStatic
    external fun safeContentWidth(viewportW: Int, insetLeft: Int, insetRight: Int): Int

    @JvmStatic
    external fun safeContentHeight(viewportH: Int, insetTop: Int, insetBottom: Int): Int
}
```

### Step 7: Build the Jetpack Compose Screen (`MainActivity.kt`)

Read live Android 15 edge-to-edge `WindowInsets.safeDrawing` values and pass them to your verified PRPL core.

```kotlin
package dev.prpl.mobile

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.dp

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            MaterialTheme {
                Surface(modifier = Modifier.fillMaxSize()) {
                    SafeLayoutScreen()
                }
            }
        }
    }
}

@Composable
fun SafeLayoutScreen() {
    val config = LocalConfiguration.current
    val density = LocalDensity.current
    val dir = LocalLayoutDirection.current
    val insets = WindowInsets.safeDrawing

    val left = with(density) { insets.getLeft(density, dir).toDp().value.toInt() }
    val right = with(density) { insets.getRight(density, dir).toDp().value.toInt() }
    val top = with(density) { insets.getTop(density).toDp().value.toInt() }
    val bottom = with(density) { insets.getBottom(density).toDp().value.toInt() }

    val safeW = ExternalLib.safeContentWidth(config.screenWidthDp, left, right)
    val safeH = ExternalLib.safeContentHeight(config.screenHeightDp, top, bottom)

    Column(
        modifier = Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text("PRPL Android 15 Native Core", style = MaterialTheme.typography.headlineSmall)
        Text("Viewport: ${config.screenWidthDp} x ${config.screenHeightDp} dp")
        Text("Z3-Verified Safe Area: $safeW x $safeH dp")
    }
}
```

### Step 8: Configure `app/build.gradle.kts`

Target Android 15 (`compileSdk = 35`, `targetSdk = 35`) and register the CMake bridge.

```kotlin
plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

android {
    namespace = "dev.prpl.mobile"
    compileSdk = 35

    defaultConfig {
        applicationId = "dev.prpl.mobile"
        minSdk = 24
        targetSdk = 35
        versionCode = 1
        versionName = "1.0.0"
        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
    }

    externalNativeBuild {
        cmake {
            path = file("src/main/cpp/CMakeLists.txt")
            version = "3.22.1"
        }
    }

    buildFeatures {
        compose = true
    }
}
```

### Step 9: Build, Install via ADB, and Verify Live Output

Assemble the debug APK, install it on your Pixel 6 API 35 emulator, and inspect runtime logs.

```bash
./gradlew assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb shell am start -n dev.prpl.mobile/.MainActivity
adb logcat -d -s AndroidRuntime:E prpl:I
```

![PRPL native Android 15 APK running compiled NativeActivity library on Pixel 6 emulator with live touch input](../assets/design-system/mobile-native-android.webp)

*Signed Android 15 APK (`dev.prpl.design`) runs compiled `libprpl_android.so` on `Pixel_6_API_35` with live touch input.*

## 3. Build a Native iOS App (XCFramework, Bridging Header, SwiftUI)

PRPL uses macOS host Xcode tools (`xcrun --sdk iphoneos` and `iphonesimulator`) to compile native Apple dynamic libraries.
It generates `module.modulemap`, `Info.plist`, and C headers ready for Swift and SwiftUI.

### Step 1: Verify macOS Xcode Command Line Tools

Confirm `xcrun` and `xcodebuild` are active on your macOS build host.

```bash
xcode-select --install
xcrun --sdk iphoneos --show-sdk-path
xcrun --sdk iphonesimulator --show-sdk-path
```

### Step 2: Compile Device and Simulator Slices

Build separate slices for `aarch64-apple-ios` (iPhone hardware) and `aarch64-apple-ios-sim` (Apple Silicon Simulator).

```bash
prpl build --shared --target aarch64-apple-ios main.prpl \
  -o build/ios-device/MobileFfi.xcframework

prpl build --shared --target aarch64-apple-ios-sim main.prpl \
  -o build/ios-sim/MobileFfi.xcframework
```

### Step 3: Merge into a Universal Multi-Slice XCFramework

Combine both compiled frameworks with `xcodebuild -create-xcframework` so one artifact runs everywhere.

```bash
xcodebuild -create-xcframework \
  -framework build/ios-device/MobileFfi.xcframework/ios-arm64/MobileFfi.framework \
  -framework build/ios-sim/MobileFfi.xcframework/ios-arm64-simulator/MobileFfi.framework \
  -output dist/MobileFfi.xcframework
```

Drag `dist/MobileFfi.xcframework` into Xcode under **Frameworks, Libraries, and Embedded Content** and select **Embed & Sign**.

### Step 4: Configure the Bridging Header (`MobileApp-Bridging-Header.h`)

If you link the header directly instead of importing the Clang module, declare it in your bridging header.

```c
#import "prpl_mobile_ffi.h"
```

When using the generated `module.modulemap`, Swift can import `MobileFfi` directly without a bridging header.

### Step 5: Write a Checked Swift Wrapper (`PrplCoreBridge.swift`)

Check every `prpl_status` return code and surface `prpl_last_error()` as a typed Swift `Error`.

```swift
import Foundation
import MobileFfi

public enum PrplError: Error, LocalizedError {
    case abiFailure(status: Int32, code: Int32)

    public var errorDescription: String? {
        switch self {
        case let .abiFailure(status, code):
            return "PRPL ABI call failed (status=\(status), error=\(code))"
        }
    }
}

private struct SafeAreaArgs {
    var viewport: Int64
    var insetA: Int64
    var insetB: Int64
}

public enum PrplCoreBridge {
    public static func safeContentWidth(viewport: Int, left: Int, right: Int) throws -> Int {
        var args = SafeAreaArgs(viewport: Int64(viewport), insetA: Int64(left), insetB: Int64(right))
        var result: Int64 = 0
        let status = withUnsafeBytes(of: &args) { inBuf in
            withUnsafeMutableBytes(of: &result) { outBuf in
                prpl_v1_safe_content_width(inBuf.baseAddress, inBuf.count, outBuf.baseAddress, outBuf.count)
            }
        }
        guard status == 0 else {
            throw PrplError.abiFailure(status: status, code: prpl_last_error())
        }
        return Int(result)
    }

    public static func safeContentHeight(viewport: Int, top: Int, bottom: Int) throws -> Int {
        var args = SafeAreaArgs(viewport: Int64(viewport), insetA: Int64(top), insetB: Int64(bottom))
        var result: Int64 = 0
        let status = withUnsafeBytes(of: &args) { inBuf in
            withUnsafeMutableBytes(of: &result) { outBuf in
                prpl_v1_safe_content_height(inBuf.baseAddress, inBuf.count, outBuf.baseAddress, outBuf.count)
            }
        }
        guard status == 0 else {
            throw PrplError.abiFailure(status: status, code: prpl_last_error())
        }
        return Int(result)
    }
}
```

### Step 6: Build the SwiftUI View (`ContentView.swift`)

Use `GeometryReader` to forward safe-area insets into `PrplCoreBridge` on every rotation or window resize.

```swift
import SwiftUI

struct ContentView: View {
    var body: some View {
        GeometryReader { proxy in
            let w = Int(proxy.size.width)
            let h = Int(proxy.size.height)
            let left = Int(proxy.safeAreaInsets.leading)
            let right = Int(proxy.safeAreaInsets.trailing)
            let top = Int(proxy.safeAreaInsets.top)
            let bottom = Int(proxy.safeAreaInsets.bottom)

            let safeW = (try? PrplCoreBridge.safeContentWidth(viewport: w, left: left, right: right)) ?? 0
            let safeH = (try? PrplCoreBridge.safeContentHeight(viewport: h, top: top, bottom: bottom)) ?? 0

            VStack(alignment: .leading, spacing: 12) {
                Text("PRPL iOS Native Core")
                    .font(.title2.bold())
                Text("Viewport: \(w) x \(h) pt")
                Text("Z3-Verified Safe Area: \(safeW) x \(safeH) pt")
            }
            .padding(24)
        }
    }
}
```

### Step 7: Build and Verify on the iOS Simulator

Compile the Xcode scheme for the Simulator, install the `.app` bundle, and launch it with `simctl`.

```bash
xcodebuild -scheme MobileApp -sdk iphonesimulator \
  -destination 'platform=iOS Simulator,name=iPhone 16' \
  -derivedDataPath build/DerivedData build

xcrun simctl boot "iPhone 16" || true
xcrun simctl install booted build/DerivedData/Build/Products/Debug-iphonesimulator/MobileApp.app
xcrun simctl launch --console booted dev.prpl.mobile
```

## 4. Supported Mobile Targets and Verification Checklist

| Target Triple | Platform | ABI / Slice | Required Host SDK |
| --- | --- | --- | --- |
| `aarch64-linux-android` | Android 64-bit ARM | `arm64-v8a` | Android NDK r26+ (`ANDROID_NDK_HOME`) |
| `armv7-linux-androideabi` | Android 32-bit ARM | `armeabi-v7a` | Android NDK r26+ (`ANDROID_NDK_HOME`) |
| `x86_64-linux-android` | Android x86_64 Emulator | `x86_64` | Android NDK r26+ (`ANDROID_NDK_HOME`) |
| `aarch64-apple-ios` | iOS Device | `ios-arm64` | macOS + Xcode (`xcrun`) |
| `aarch64-apple-ios-sim` | iOS Apple Silicon Sim | `ios-arm64-simulator` | macOS + Xcode (`xcrun`) |
| `x86_64-apple-ios` | iOS Intel Simulator | `ios-x86_64-simulator` | macOS + Xcode (`xcrun`) |

Before shipping a release, verify every layer end to end:

1. Run `prpl check`, `prpl prove`, and `prpl test` on your shared PRPL core.
2. Confirm both Android `.so` libraries load cleanly with zero `UnsatisfiedLinkError` exceptions.
3. Confirm your universal `MobileFfi.xcframework` contains both device and simulator slices.
4. Inspect shared W3C DTCG tokens in the [Design System Studio](../design-system.html) and [Cross-Platform App Guide](design-system-and-tui.md).
5. Compare token emission and Z3 proof timings in the [Design System and TUI benchmark suite](../benchmarks.html?suite=design_tokens_tui).

See also the [FFI and Interop Guide](ffi-and-interop.md) and `examples/mobile_ffi/`.
