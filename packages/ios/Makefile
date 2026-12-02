THEOS ?= $(HOME)/theos
TARGET := iphone:clang:latest:18.0
ARCHS := arm64
THEOS_PACKAGE_SCHEME := rootless

ROOT := $(abspath ../..)
ASTRAL_VERSION := $(shell cat $(ROOT)/version.txt)
PACKAGE_VERSION := $(ASTRAL_VERSION)
SIGNING_KEY := $(shell cat $(ROOT)/keys/plugin-signing.pub)
CORE := $(abspath ../core)
LUA := $(ROOT)/vendor/lua
LUA_SOURCES := lapi lcode lctype ldebug ldo ldump lfunc lgc llex lmem lobject lopcodes lparser lstate lstring ltable ltm lundump lvm lzio lauxlib lbaselib lstrlib ltablib lmathlib lutf8lib lcorolib

GENERATED := $(abspath .theos/generated)
RUST_TARGET := aarch64-apple-ios
NATIVE := $(abspath native)
ASTRAL_RUST_PROFILE ?= device
RUST_LIBRARY := $(ROOT)/target/$(RUST_TARGET)/$(ASTRAL_RUST_PROFILE)/libastral_ios.a

include $(THEOS)/makefiles/common.mk

TWEAK_NAME := astral
astral_FILES := $(wildcard sources/*.mm sources/*.m sources/*.c sources/*.S sources/*.cpp) $(addprefix $(LUA)/,$(addsuffix .c,$(LUA_SOURCES)))
ASTRAL_COMMIT ?= $(shell git -C $(ROOT) rev-parse --short=9 HEAD 2>/dev/null || echo unknown)
astral_CFLAGS := -fobjc-arc -flto=thin -Isources -I$(CORE)/wire -I$(GENERATED) -I$(LUA) -DLUA_USE_POSIX -DASTRAL_VERSION=\"$(ASTRAL_VERSION)\" -DASTRAL_COMMIT=\"$(ASTRAL_COMMIT)\" -DASTRAL_SIGNING_KEY=\"$(SIGNING_KEY)\"
astral_CCFLAGS := -std=c++20 -fno-cxx-modules
astral_CFLAGS += -DASTRAL_PACKAGE_VERSION=\"$(PACKAGE_VERSION)\"
astral_LDFLAGS := -flto=thin $(RUST_LIBRARY)
astral_FRAMEWORKS := Foundation UIKit Photos UserNotifications AVFoundation AVKit Security MetricKit UniformTypeIdentifiers ImageIO AuthenticationServices SafariServices WebKit Network QuartzCore QuickLook

include $(THEOS_MAKE_PATH)/tweak.mk

$(THEOS_OBJ_DIR)/$(TWEAK_NAME).dylib: $(RUST_LIBRARY)

before-all::
	cd $(ROOT) && mbx run --quiet -p astral-tools -- headers
	IPHONEOS_DEPLOYMENT_TARGET=18.0 mbx build --profile $(ASTRAL_RUST_PROFILE) --quiet --target $(RUST_TARGET) -p astral-ios --manifest-path "$(ROOT)/Cargo.toml"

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
