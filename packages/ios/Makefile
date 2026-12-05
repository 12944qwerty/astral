THEOS ?= $(HOME)/theos
TARGET := iphone:clang:latest:18.0
ARCHS := arm64
THEOS_PACKAGE_SCHEME := rootless

ROOT := $(abspath ../..)
ASTRAL_VERSION := $(shell cat $(ROOT)/version.txt)
PACKAGE_VERSION := $(ASTRAL_VERSION)
SIGNING_KEY := $(shell cat $(ROOT)/keys/plugin-signing.pub)
CORE := $(abspath ../core)
PLUTO := $(ROOT)/vendor/pluto/src
PLUTO_SOURCES := $(addprefix $(ROOT)/,$(shell cat $(CORE)/lua/pluto/sources.txt))

GENERATED := $(abspath .theos/generated)
RUST_TARGET := aarch64-apple-ios
NATIVE := $(abspath native)
ASTRAL_RUST_PROFILE ?= device
RUST_LIBRARY := $(ROOT)/target/$(RUST_TARGET)/$(ASTRAL_RUST_PROFILE)/libastral_ios.a

ifeq ($(shell uname -s),Linux)
IOS_CLANG ?= $(firstword $(wildcard /usr/bin/clang-21) $(shell command -v clang))
IOS_TOOLCHAIN := $(THEOS)/toolchain/linux/iphone/bin
TARGET_CC := $(IOS_CLANG)
IOS_CLANGXX := $(subst clang,clang++,$(IOS_CLANG))
TARGET_CXX := $(IOS_CLANGXX)
TARGET_LD := $(IOS_CLANGXX)
ASTRAL_PLATFORM_FILES := linux/availability.c
endif

include $(THEOS)/makefiles/common.mk

TWEAK_NAME := astral
astral_FILES := $(wildcard sources/*.mm sources/*.m sources/*.c sources/*.S sources/*.cpp) $(PLUTO_SOURCES) $(ASTRAL_PLATFORM_FILES)
ASTRAL_COMMIT ?= $(shell git -C $(ROOT) rev-parse --short=9 HEAD 2>/dev/null || echo unknown)
astral_CFLAGS := -fobjc-arc -flto=thin -Isources -I$(CORE)/wire -I$(GENERATED) -I$(PLUTO) -DLUA_USE_LONGJMP -DASTRAL_VERSION=\"$(ASTRAL_VERSION)\" -DASTRAL_COMMIT=\"$(ASTRAL_COMMIT)\" -DASTRAL_SIGNING_KEY=\"$(SIGNING_KEY)\"
astral_CCFLAGS := -std=c++20 -fno-cxx-modules
$(foreach source,$(PLUTO_SOURCES),$(eval $(source)_CFLAGS := -w))
astral_CFLAGS += -DASTRAL_PACKAGE_VERSION=\"$(PACKAGE_VERSION)\"
astral_LDFLAGS := -flto=thin $(RUST_LIBRARY)
astral_FRAMEWORKS := Foundation UIKit CoreGraphics CoreText CoreMedia PhotosUI Photos UserNotifications AVFoundation AVKit Security MetricKit UniformTypeIdentifiers ImageIO AuthenticationServices SafariServices WebKit Network QuartzCore QuickLook

include $(THEOS_MAKE_PATH)/tweak.mk

$(THEOS_OBJ_DIR)/$(TWEAK_NAME).dylib: $(RUST_LIBRARY)

ifeq ($(shell uname -s),Linux)
IOS_SDK := $(lastword $(sort $(wildcard $(THEOS)/sdks/iPhoneOS*.sdk)))
IOS_SUBFRAMEWORKS := -iframework $(IOS_SDK)/System/Library/SubFrameworks
astral_CFLAGS += $(IOS_SUBFRAMEWORKS)
astral_LDFLAGS += -fuse-ld=lld
MODULESFLAGS :=
astral_CCFLAGS += -std=gnu++20
IOS_AR := $(firstword $(wildcard $(IOS_TOOLCHAIN)/llvm-ar) $(shell command -v llvm-ar-21) $(shell command -v llvm-ar))
IOS_CFLAGS := -target arm64-apple-ios18.0 -isysroot $(IOS_SDK) $(IOS_SUBFRAMEWORKS)
RUST_IOS_ENV := SDKROOT="$(IOS_SDK)" CC_aarch64_apple_ios="$(IOS_CLANG)" CXX_aarch64_apple_ios="$(IOS_CLANGXX)" AR_aarch64_apple_ios="$(IOS_AR)" CFLAGS_aarch64_apple_ios="$(IOS_CFLAGS)" CXXFLAGS_aarch64_apple_ios="$(IOS_CFLAGS)"
endif

RUST_PGO_ENV := $(if $(and $(filter release,$(ASTRAL_RUST_PROFILE)),$(ASTRAL_PGO_PROFILE)),RUSTFLAGS="-Cprofile-use=$(ASTRAL_PGO_PROFILE) -Cllvm-args=-no-pgo-warn-mismatch")

before-all::
	cd $(ROOT) && mbx run --quiet -p astral-tools -- headers
	cd $(ROOT) && mbx run --quiet -p astral-tools -- prune-theos
	$(RUST_IOS_ENV) $(RUST_PGO_ENV) IPHONEOS_DEPLOYMENT_TARGET=18.0 mbx build --profile $(ASTRAL_RUST_PROFILE) --quiet --target $(RUST_TARGET) -p astral-ios --manifest-path "$(ROOT)/Cargo.toml"

before-package::
	cd $(ROOT) && mbx run --quiet -p astral-tools -- stage "$(THEOS_STAGING_DIR)/usr/lib/astral"

ROOTHIDE_STAGING := $(abspath .theos/_roothide)
ROOTHIDE_PACKAGE := $(THEOS_PACKAGE_DIR)/$(THEOS_PACKAGE_NAME)_$(_THEOS_INTERNAL_PACKAGE_VERSION)_iphoneos-arm64e.deb

after-package::
	@rm -rf "$(ROOTHIDE_STAGING)"
	@mkdir -p "$(ROOTHIDE_STAGING)"
	@cp -R "$(THEOS_STAGING_DIR)$(THEOS_PACKAGE_INSTALL_PREFIX)/." "$(ROOTHIDE_STAGING)/"
	@cp -R "$(THEOS_STAGING_DIR)/DEBIAN" "$(ROOTHIDE_STAGING)/DEBIAN"
	@sed -i.original 's/^Architecture: .*/Architecture: iphoneos-arm64e/' "$(ROOTHIDE_STAGING)/DEBIAN/control"
	@rm "$(ROOTHIDE_STAGING)/DEBIAN/control.original"
	@COPYFILE_DISABLE=1 $(FAKEROOT) -r $(_THEOS_PLATFORM_DPKG_DEB) -Z$(_THEOS_PLATFORM_DPKG_DEB_COMPRESSION) -z$(THEOS_PLATFORM_DEB_COMPRESSION_LEVEL) -b "$(ROOTHIDE_STAGING)" "$(ROOTHIDE_PACKAGE)"
