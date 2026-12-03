#!/usr/bin/env just --justfile

set windows-shell := ['powershell']

vendor := if os() == 'windows' { "-pc" } else if os() == 'darwin' { "-apple" } else { "-unknown" }
build := if os() == 'windows' { "-msvc" } else if os() == 'darwin' { "" } else { "-gnu" }
vsc-os := if os() == 'windows' { "win32" } else { os() }
vsc-arch := if arch() == "x86_64" { "x64" } else { "arm64" }
package-name := replace_regex(`npm pkg get name`, "\"", "")
orig-package-os := replace_regex(`npm pkg get os`, "\\{}", "")
orig-package-cpu := replace_regex(`npm pkg get cpu`, "\\{}", "")
native-triple := (arch() + vendor + "-" + os() + build)
native-vscode-platform := (vsc-os + "-" + vsc-arch)

# Version of the Dioxus CLI (`dx`) used to build trigger-flow-ui-rs.
dx-version := "0.7.9"

default triple=native-triple:
    @echo "{{ package-name }}"
    @just --list

pr triple=native-triple: init fmt lint (build triple) test (package triple)


init: init-trigger-flow-ui init-rust init-root

check-fmt: check-fmt-trigger-flow-ui check-fmt-rust

fmt: fmt-trigger-flow-ui fmt-rust

lint: lint-trigger-flow-ui lint-rust


build triple=native-triple: build-trigger-flow-ui (build-rust triple)

build-release triple=native-triple:
    just build-release-trigger-flow-ui
    just build-release-rust {{ triple }}

test: test-trigger-flow-ui test-rust

test-cov: test-cov-rust

sbom: sbom-trigger-flow-ui sbom-rust sbom-root

pre-package triple=native-triple target-dir="": pre-package-trigger-flow-ui (pre-package-rust triple)
    {{ if target-dir != "" { "rm -r " + target-dir + "/bin" + "/*" } else { "" } }}
    {{ if target-dir != "" { "cp -r bin/* '" + target-dir + "/bin'" } else { "" } }}

package vscode-platform=native-vscode-platform os=os() cpu=arch() triple=native-triple: && packaging-cleanup
    npm pkg set "name={{ package-name }}-{{ vscode-platform }}" --verbose
    npm pkg set "os[0]={{ os }}" --verbose
    npm pkg set "cpu[0]={{ cpu }}" --verbose
    cat package.json
    npm pack

packaging-cleanup:
    npm pkg set "name={{ package-name }}" --verbose
    npm pkg {{ if orig-package-os != "" { 'set "os[0]={{orig-package-os}}"' } else { 'delete "os"' } }} --verbose
    npm pkg {{ if orig-package-cpu != "" { 'set "cpu[0]={{orig-package-cpu}}"' } else { 'delete "cpu"' } }} --verbose

################################################################################
# INIT #########################################################################
################################################################################

# Initialize the root npm project
[group("init")]
init-root:
    npm install --devDependencies

# Initialize the trigger-flow-ui project (Dioxus/WASM)
[group("init")]
[group("trigger-flow-ui")]
[working-directory: 'trigger-flow-ui-rs']
init-trigger-flow-ui:
    rustup target add wasm32-unknown-unknown
    cargo check --target wasm32-unknown-unknown

# Install the Dioxus CLI (dx) used to bundle trigger-flow-ui-rs (no-op if already installed)
[group("init")]
[group("trigger-flow-ui")]
install-dx:
    cargo install dioxus-cli --version {{ dx-version }} --locked

# Initialize all rust projects
[group("init")]
[group("rust")]
init-rust:
    cargo check

################################################################################
# CHECK-FMT ####################################################################
################################################################################

# trigger-flow-ui
[group("check-fmt")]
[group("trigger-flow-ui")]
[working-directory: 'trigger-flow-ui-rs']
check-fmt-trigger-flow-ui:
    cargo fmt --check

# Rust
[group("check-fmt")]
[group("rust")]
check-fmt-rust:
    cargo fmt --check

################################################################################
# FMT ##########################################################################
################################################################################
# trigger-flow-ui
[group("fmt")]
[group("trigger-flow-ui")]
[working-directory: 'trigger-flow-ui-rs']
fmt-trigger-flow-ui:
    cargo fmt

# Rust
[group("fmt")]
[group("rust")]
fmt-rust:
    cargo fmt

################################################################################
# LINT #########################################################################
################################################################################
# trigger-flow-ui
[group("lint")]
[group("trigger-flow-ui")]
[working-directory: 'trigger-flow-ui-rs']
lint-trigger-flow-ui: init-trigger-flow-ui
    cargo clippy --target wasm32-unknown-unknown

# Rust
[group("lint")]
[group("rust")]
lint-rust: init-root
    cargo clippy
    cargo clippy --tests

################################################################################
# BUILD ########################################################################
################################################################################
# trigger-flow-ui
[group("build")]
[group("trigger-flow-ui")]
[working-directory: 'trigger-flow-ui-rs']
build-trigger-flow-ui: init-trigger-flow-ui install-dx
    dx build

# Rust
[group("build")]
[group("rust")]
build-rust triple=native-triple:
    cargo build --target {{ triple }}

################################################################################
# BUILD-RELEASE ################################################################
################################################################################
# trigger-flow-ui
[group("build-release")]
[group("trigger-flow-ui")]
[working-directory: 'trigger-flow-ui-rs']
build-release-trigger-flow-ui: init-trigger-flow-ui install-dx
    dx build --release

# Rust
[group("build-release")]
[group("rust")]
build-release-rust triple=native-triple:
    cargo build --release --target {{ triple }}

# All
[group("all")]
[group("build-release")]
compile-toolkit:
    code . --"{{ env("TOOLKIT_DIR", "\\") }}"
    code --profile-temp --extensionDevelopmentPath="{{ env("TOOLKIT_DIR", "\\") }}"

build-release-dev triple=native-triple:
    just build-release {{ triple }}
    just pre-package {{ triple }} "{{ env("TARGET_DIR", "\\") }}"
    just compile-toolkit

################################################################################
# TEST #########################################################################
################################################################################
# trigger-flow-ui
[group("test")]
[group("trigger-flow-ui")]
[working-directory: 'trigger-flow-ui-rs']
test-trigger-flow-ui:
    cargo test

# Rust
[group("rust")]
[group("test")]
test-rust:
    -rm -r "{{ env("TEST_DIR", "test-results") }}"
    -mkdir -p '{{ env("TEST_DIR", "test-results") }}'
    cargo nextest r --all --all-targets
    @mv test-results/default/* "{{ env("TEST_DIR", "test-results") }}"
    @rm -r test-results/default

################################################################################
# TEST-COV #####################################################################
################################################################################
# trigger-flow-ui
#[group("test-cov")]
#[group("trigger-flow-ui")]
#[working-directory: 'trigger-flow-ui']
#test-cov-trigger-flow-ui: init-trigger-flow-ui
#    echo "TODO"
#    #npx ng test --code-coverage #Requires chrome instance

# Rust
[group("rust")]
[group("test-cov")]
test-cov-rust $CARGO_TERM_VERBOSE="true":
    -rm -r "{{ env("TEST_DIR", "test-results") }}"
    -mkdir -p '{{ env("TEST_DIR", "test-results") }}'
    cargo llvm-cov nextest --cobertura --branch > "{{ env("TEST_DIR", "test-results") }}/trigger-flow-rust.cobertura.xml"
    @mv test-results/default/* "{{ env("TEST_DIR", "test-results") }}"
    @rm -r test-results/default

################################################################################
# SBOM #########################################################################
################################################################################

[group("root")]
[group("sbom")]
sbom-root: init-root
    npx @cyclonedx/cyclonedx-npm --output-format JSON --package-lock-only --output-reproducible --output-file root.npm.cdx.json

# trigger-flow-ui
[group("sbom")]
[group("trigger-flow-ui")]
[working-directory: 'trigger-flow-ui-rs']
sbom-trigger-flow-ui:
    cargo cyclonedx --format json --describe crate -vvv

# Rust
[group("rust")]
[group("sbom")]
sbom-rust:
    cargo cyclonedx --format json --all --describe crate -vvv

################################################################################
# PACKAGE ######################################################################
################################################################################

prep-package:
    -rm -r bin
    -mkdir -p bin

# Build must be run first. Not a hard requirement here because we don't want to build
# again in CI. kic-trigger-flow serves the UI from `bin/browser/index.html`.
[group("package")]
[group("trigger-flow-ui")]
[working-directory: 'trigger-flow-ui-rs']
pre-package-trigger-flow-ui: prep-package
    cp -r target/dx/trigger-flow-ui-rs/release/web/public ../bin/browser

# Build must be run first. Not a hard requirement here because we don't want to build
# again in CI
[group("package")]
[group("rust")]
pre-package-rust triple=native-triple: prep-package
    cp target/{{ triple }}/release/kic-* ./bin
    -rm bin/*.pdb
    -rm bin/*.d
