#![allow(unused, dead_code)]
// Test cases for the bare_instrument_fields lint.
// NB: tracing is not available in the UI test environment. The lint is
// pre-expansion so it fires on the attribute syntax regardless.

// --- Bare param with skip_all: should warn "creates an Empty span field" ---

#[instrument(skip_all, fields(name))]
fn bare_param_skip_all(name: &str) {}

#[instrument(skip_all, fields(x = 1, y))]
fn bare_mixed_skip_all(x: u32, y: u32) {}

#[instrument(skip_all, fields(from, to))]
fn bare_multiple_skip_all(from: u64, to: u64) {}

// --- Bare param without skip_all: should warn "shadows the auto-captured" ---

#[instrument(fields(name))]
fn bare_param_no_skip(name: &str) {}

// --- Bare non-param, never recorded: should warn "permanently Empty" ---

#[instrument(skip_all, fields(payload))]
fn unrecorded_non_param(x: u32) {}

#[instrument(fields(phantom))]
fn unrecorded_no_skip(x: u32) {}

// --- Bare non-param, recorded via .record() in body: should NOT warn ---

#[instrument(skip_all, fields(evicted_count))]
fn recorded_non_param() {
    span.record("evicted_count", 42);
}

// --- Bare param, recorded via .record() in body: should NOT warn ---

#[instrument(skip_all, fields(wibble))]
fn recorded_param(wibble: u8) {
    span.record("wibble", 9);
}

// --- Bare non-param, string literal but NOT .record(): should warn ---

#[instrument(skip_all, fields(misleading))]
fn string_literal_not_record() {
    let _ = "misleading";
}

// --- Destructured param: should warn ---

#[instrument(skip_all, fields(bundle_id))]
fn destructured_param((bundle_id, other): (String, u32)) {}

// --- Assigned fields: should NOT warn ---

#[instrument(skip_all, fields(epoch = 42))]
fn assigned_value() {}

// --- Format-hinted captures: should NOT warn ---

#[instrument(skip_all, fields(%hash))]
fn display_hint(hash: u64) {}

#[instrument(skip_all, fields(?debug_val))]
fn debug_hint(debug_val: u64) {}

// --- No fields at all: should NOT warn ---

#[instrument(skip_all)]
fn no_fields(x: u32) {}

// --- Non-param field, recorded via .record() in body: should NOT warn ---

#[instrument(skip_all, fields(custom_counter))]
fn non_param_recorded() {
    span.record("custom_counter", 1);
}

fn main() {}