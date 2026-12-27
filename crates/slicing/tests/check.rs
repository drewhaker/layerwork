use layerwork_slicing::{compare, verify, Profile, Report, Request, Tool, PRUSA_VERSION};
use std::{path::Path, sync::atomic::AtomicBool, time::Duration};
const FIXTURE: &str = include_str!("fixtures/mk4s-2.7.2.gcode");
fn target() -> Profile {
    Profile {
        first_mm_s: 22.,
        outer_mm_s: 40.,
        inner_mm_s: 72.,
        tools: vec![Tool {
            nozzle_c: [207, 205],
            bed_c: [58, 55],
            filament_diameter_mm: 1.75,
            max_flow_mm3_s: 14.5,
        }],
    }
}
#[test]
fn real_slice_and_deliberate_discrepancies() {
    let profile = target();
    assert!(matches!(
        compare(FIXTURE, &profile),
        Report::Pass {
            moves: 24,
            limited: 12
        }
    ));
    assert!(matches!(
        compare(&FIXTURE.replace("M104 S205", "M104 S222"), &profile),
        Report::Discrepancy {
            field: "Nozzle °C",
            ..
        }
    ));
    assert!(matches!(
        compare(&FIXTURE.replace("M190 S58", "M190 S60"), &profile),
        Report::Discrepancy {
            field: "Bed °C",
            ..
        }
    ));
    assert!(matches!(
        compare(&FIXTURE.replace("F1320", "F3000"), &profile),
        Report::Discrepancy {
            field: "Speed mm/s",
            ..
        }
    ));
    assert!(matches!(
        compare(
            &FIXTURE.replace("perimeter_speed = 72", "perimeter_speed = 62"),
            &profile
        ),
        Report::Discrepancy {
            field: "perimeter_speed",
            ..
        }
    ));
}
#[test]
fn flow_limited_relative_moves_and_travel() {
    let text="M104 S207\nM140 S58\nM83\n;LAYER_CHANGE\n;TYPE:Perimeter\nG0 X30 F8000\nG1 X40 E5 F720\nG1 X50 E5\n";
    assert_eq!(
        compare(text, &target()),
        Report::Pass {
            moves: 2,
            limited: 2
        }
    );
    assert!(matches!(
        compare(&text.replace("F720", "F900"), &target()),
        Report::Discrepancy { .. }
    ));
    assert!(matches!(
        compare("G0 X25 F4000", &target()),
        Report::Unsupported(_)
    ));
}
fn request<'a>(cli: &'a Path, profile: &'a Profile) -> Request<'a> {
    Request {
        cli,
        target: "PrusaSlicer",
        version: PRUSA_VERSION,
        model: "MK4S",
        nozzle_mm: 0.4,
        snapshot: b"",
        profile,
    }
}
#[test]
fn absent_cli_is_unavailable() {
    assert!(matches!(
        verify(
            request(Path::new("missing"), &target()),
            Duration::from_secs(1),
            &AtomicBool::new(false)
        ),
        Report::Unavailable(_)
    ));
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn deadline_and_cancellation() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let exe = root.path().join("slow");
    std::fs::write(&exe, b"#!/bin/sh\nexec /bin/sleep 5\n").unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        verify(
            request(&exe, &target()),
            Duration::from_millis(60),
            &AtomicBool::new(false)
        ),
        Report::Unavailable("Timed out")
    );
    assert_eq!(
        verify(
            request(&exe, &target()),
            Duration::from_secs(1),
            &AtomicBool::new(true)
        ),
        Report::Unavailable("Canceled")
    );
}

#[test]
#[ignore = "requires the native PrusaSlicer 2.7.2 CLI and generated MK4S 0.4 mm fixture"]
fn native_mk4s() {
    let exe = std::env::var_os("LAYERWORK_TEST_PRUSA").unwrap();
    let snapshot = std::fs::read(std::env::var_os("LAYERWORK_TEST_3MF").unwrap()).unwrap();
    let profile = target();
    let result = verify(
        Request {
            snapshot: &snapshot,
            ..request(Path::new(&exe), &profile)
        },
        Duration::from_secs(30),
        &AtomicBool::new(false),
    );
    assert!(matches!(result, Report::Pass { .. }), "{result:?}");
}
