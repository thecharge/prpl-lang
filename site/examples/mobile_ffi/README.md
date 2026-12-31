# Mobile FFI & Safe-Area Core

This package provides a pure PRPL core for Android and iOS apps.
It exports checked `prpl_view` helpers, safe-area layout math, and integer dot products.
Proof blocks verify portrait and landscape bounds at compile time.

## Run Locally

```sh
prpl check examples/mobile_ffi/main.prpl
prpl prove examples/mobile_ffi/main.prpl
prpl test examples/mobile_ffi/
```

## Build Shared Libraries

Build an Android JNI shared library with the host Android NDK:

```sh
prpl build --shared --target aarch64-linux-android examples/mobile_ffi/main.prpl -o libmobile_ffi.so
```

Build an iOS XCFramework with host Xcode tools:

```sh
prpl build --shared --target aarch64-apple-ios examples/mobile_ffi/main.prpl -o MobileFfi.xcframework
```

The shared ABI returns explicit `prpl_status` codes and rewinds arena memory after each call.
