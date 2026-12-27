//! Log only fixed explanations. Even an error's outer context can contain
//! account identifiers, filenames, model output or a Git command's stderr.
use std::io::ErrorKind;

pub(super) const CANCELED: &str = "The operation was canceled.";
const UNKNOWN: &str = "Cause unknown. Check the message shown in Layerwork.";

pub(super) fn explain(error: &anyhow::Error) -> &'static str {
    error
        .chain()
        .find_map(|cause| {
            if let Some(io) = cause.downcast_ref::<std::io::Error>() {
                return io_reason(io.kind()).or_else(|| known(&io.to_string()));
            }
            if let Some(json) = cause.downcast_ref::<serde_json::Error>() {
                return match json.io_error_kind() {
                    Some(kind) => io_reason(kind),
                    None => Some("JSON was incomplete, malformed or incompatible."),
                };
            }
            known(&cause.to_string())
        })
        .unwrap_or(UNKNOWN)
}

fn io_reason(kind: ErrorKind) -> Option<&'static str> {
    Some(match kind {
        ErrorKind::NotFound => "A required file or program was not found.",
        ErrorKind::PermissionDenied => "The operating system denied access.",
        ErrorKind::ReadOnlyFilesystem => "The filesystem is read-only.",
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => "Available storage or quota ran out.",
        ErrorKind::AlreadyExists => "The destination already exists.",
        ErrorKind::WouldBlock | ErrorKind::ResourceBusy => "The resource is busy. Retry later.",
        ErrorKind::NotADirectory | ErrorKind::IsADirectory => "A path has the wrong file type.",
        ErrorKind::TimedOut => "The operation timed out.",
        ErrorKind::UnexpectedEof => "The input ended before it was complete.",
        ErrorKind::ConnectionRefused => "The connection was refused.",
        ErrorKind::ConnectionAborted | ErrorKind::ConnectionReset => {
            "The connection was interrupted."
        }
        _ => return None,
    })
}

// These already describe the failure clearly. Return the *constant*, never
// the matching input, which may be followed by private diagnostic details.
const HEADLINES: &[&str] = &[
    "A ChatGPT request is in progress.",
    "ChatGPT sign-in timed out.",
    "ChatGPT sign-in was declined or canceled.",
    "ChatGPT could not verify this identity.",
    "OpenAI denied access.",
    "ChatGPT plan usage is disabled.",
    "This account or workspace is ineligible for ChatGPT plan usage.",
    "No plan models are available for this ChatGPT account.",
    "The selected model or input is unsupported.",
    "ChatGPT is temporarily unavailable.",
    "ChatGPT could not complete the request.",
    "ChatGPT declined this request.",
    "ChatGPT declined this request or returned unsupported content.",
    "ChatGPT returned an ambiguous answer.",
    "ChatGPT returned no final answer.",
    "The assistant returned a truncated reply.",
    "The assistant returned an unsupported label response.",
    "The assistant returned unsupported reply fields.",
    "OpenAI rejected the client registration.",
    "Assistant worker stopped.",
    "The assistant requested a tool.",
    "Assistant CLI timed out.",
    "The assistant CLI returned an incomplete or unsupported response.",
    "Antigravity CLI could not complete this request.",
    "Claude Code could not complete the request.",
    "The Codex account does not match this ChatGPT sign-in.",
    "This ChatGPT account did not report a weekly limit.",
    "The response references a different request or design.",
    "The proposed edits disagree with the list of affected parts.",
    "The suggested part was not included on the target plate.",
    "Choose a branch included in this request.",
    "Select a branch other than main.",
    "The main branch cannot be deleted.",
    "Type the branch name to confirm unmerged changes.",
    "Choose each resolution and preview the complete merge first.",
    "These branches have no common checkpoint.",
    "The destination changed.",
    "Choose a build plate from this project.",
    "Choose a plate before a design operation.",
    "Use at most eight features in a solid.",
    "Use 3 to 128 distinct outline points.",
    "The joined feature needs to overlap the part.",
    "The cutting tool does not remove material.",
    "Solid operation exceeds the detail budget.",
    "Solid input exceeds the triangle limit.",
    "Solid result exceeds the triangle limit.",
    "Solid result has open edges.",
    "A solid needs a closed mesh with consistent edges.",
    "A solid needs a closed, outward-facing surface.",
    "Solid operation left no printable volume.",
    "Solid result exceeds the detail budget or has open edges.",
    "Assign one color to each part before combining solids.",
    "Assign the same material to both parts before joining them.",
    "Assign one color before splitting this part into separate objects.",
    "Degenerate triangle.",
    "Remove duplicate points or intermediate points on a straight edge.",
    "A part can have at most ten nested solid features.",
    "Attach a label photo before reading a spool.",
    "The suggestion uses a filament outside the shared colors.",
    "This operation requires every part on the active plate.",
    "Choose 1–3 cuts and one filament for each resulting band.",
    "Choose different spools for neighboring bands.",
    "Choose an in-stock color compatible with the printer and process.",
    "Place the split strictly inside the selected dimension.",
    "The saved color differs from the library.",
    "Request one change per part being colored.",
    "Review color changes separately from variants or arrangement.",
    "A saved checkpoint only permits a branch or tag proposal.",
    "These values are already applied.",
    "There is no draft to commit.",
    "Dimensions must be positive.",
    "The project or library needs a newer version of Layerwork.",
    "Could not lock project for editing.",
    "Enter a project name.",
    "Choose a source project first.",
    "Choose a checkpoint.",
    "Choose a project name of 1–240 printable characters.",
    "Use an absolute location or begin with ~/.",
    "Use a printable project location.",
    "Project location must be a directory.",
    "Choose a location outside existing projects, backups and restored copies.",
    "Could not lock settings.",
    "Enter the executable name or path.",
    "Choose the Studio .exe file.",
    "Choose Bambu Studio.app or the Studio executable inside the app.",
    "Choose a regular Studio project file.",
    "Choose an STL, 3MF or STEP model.",
    "The site did not send a model.",
    "Could not download the model.",
    "The model download was interrupted.",
    "Remove another attachment to keep at most eight stills.",
    "Reduce the total resolution of these images.",
    "No camera detected.",
    "Connect to a private IPv4 network shared with your phone, then try again.",
    "Cannot open phone camera on this network.",
    "Cannot start phone camera.",
    "Phone camera expired.",
    "Phone camera stopped.",
    "STEP conversion timed out.",
    "Confirm a spool or slot for each material.",
    "Choose a nonempty build plate.",
    "Select up to 36 plates using at most 32 filament revisions in total.",
    "Some parts do not fit the selected printer.",
    "Choose a different tray for each revision.",
    "The regenerated file differs from its receipt.",
];

// Match the complete first sentence against constants, including the
// one-based copy number. Never interpolate a prefix, position or reason
// from a provider response, file or model into the diagnostic.
macro_rules! pattern_failures {
    ($($n:literal),+) => {
        &[$(
            concat!("Pattern position ", $n, " · Solid operation exceeds the detail budget."),
            concat!("Pattern position ", $n, " · Solid input exceeds the triangle limit."),
            concat!("Pattern position ", $n, " · Solid result exceeds the triangle limit."),
            concat!("Pattern position ", $n, " · Solid result has open edges."),
            concat!("Pattern position ", $n, " · Solid result exceeds the detail budget or has open edges."),
            concat!("Pattern position ", $n, " · The joined feature needs to overlap the part."),
            concat!("Pattern position ", $n, " adds no material."),
        )+]
    };
}
const PATTERN_FAILURES: &[&str] =
    pattern_failures!(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16);

fn known(message: &str) -> Option<&'static str> {
    // The adapter appends HTTP details after the first sentence. A handoff
    // may prepend the one-based plate number to the underlying error.
    let message = message
        .strip_prefix("Plate ")
        .and_then(|s| s.split_once(" · "))
        .filter(|(n, _)| n.parse::<usize>().is_ok())
        .map_or(message, |(_, detail)| detail);
    let first = message.split(". ").next()?.trim_end_matches('.');
    let first = if let Some(position) = first.strip_prefix("Pattern position ") {
        if let Some(reason) = PATTERN_FAILURES
            .iter()
            .find(|s| s.trim_end_matches('.') == first)
        {
            return Some(reason);
        }
        // Preserve the general explanation without the position for all
        // other recognized errors, including noncanonical numeric prefixes.
        let (number, detail) = position.split_once(" · ")?;
        number.parse::<usize>().ok()?;
        detail
    } else {
        first
    };
    if let Some(reason) = HEADLINES.iter().find(|s| s.trim_end_matches('.') == first) {
        return Some(reason);
    }
    Some(match first {
        "Canceled" | "Import canceled" | "Canceled before saving the 3MF"
        | "Media selection canceled" | "Photo decoding canceled" => CANCELED,

        // Local account storage and the ChatGPT adapter.
        "Unlock the desktop keyring or start a Secret Service session and retry"
        | "Unlock your login keychain and check access to the stored Layerwork ChatGPT account data"
        | "Sign in with the same Windows user and check access to the stored Layerwork ChatGPT account data" =>
            "Layerwork could not access the protected ChatGPT account store.",
        "The recovery entry for Layerwork ChatGPT accounts is damaged"
        | "The desktop keyring did not save the complete ChatGPT record" =>
            "The protected account record is damaged or incomplete.",
        "The ChatGPT keyring record is full" | "The saved ChatGPT record exceeds the supported size" =>
            "The saved ChatGPT accounts exceed the storage limit.",
        "Wait for the saved account check, then press Send" => "Account lookup is still running.",
        "Sign in to ChatGPT first" | "Sign in to ChatGPT again"
        | "Connect your ChatGPT account, then press Send" =>
            "Connect an eligible ChatGPT account before sending.",
        "ChatGPT did not accept the current grant" | "The ChatGPT grant expired or was revoked"
        | "The ChatGPT session expired" | "Invalid ChatGPT grant" =>
            "The ChatGPT session is invalid or expired. Sign in again.",
        "Choose a ChatGPT model, then press Send" | "Select an available model for this ChatGPT account" =>
            "No available ChatGPT model is selected.",
        "Choose a model with image input or remove the attachments" =>
            "The selected model does not accept images.",
        "ChatGPT usage limit reached" => "ChatGPT usage limit reached. Check Manage usage.",
        "ChatGPT timed out" => "ChatGPT timed out. Check connectivity.",
        "Cannot connect to ChatGPT" => "Connection to ChatGPT failed.",
        "ChatGPT connection interrupted" | "ChatGPT stream interrupted"
        | "ChatGPT stream ended before completion" | "ChatGPT returned an incomplete response"
        | "ChatGPT stopped before completing the response" =>
            "The ChatGPT response ended before completion.",
        "Could not contact the local Codex CLI"
        | "Install the optional Codex CLI and sign in with ChatGPT, or open Manage usage" =>
            "The local Codex CLI is unavailable.",

        // Preparation, interpretation and review.
        "Remove file paths or credential-like text before continuing" =>
            "A path or possible credential triggered the privacy check.",
        "Project context exceeds the ChatGPT request limits"
        | "Enter a request with at most 128 KiB of text and context" =>
            "The request exceeds the context limit.",
        "The account, model or checkpoint changed" | "The project or inventory changed"
        | "The checkpoint changed" | "The project changed" | "The draft changed"
        | "The draft or checkpoint changed" | "The working draft changed" | "The scene changed" =>
            "The source or selection changed. Retry with the current state.",
        "Layerwork could not read the assistant reply" => "The assistant did not return one JSON object.",
        "Unexpected response format" | "Unexpected response format from ChatGPT"
        | "Malformed ChatGPT event" | "Unexpected action in ChatGPT response"
        | "Missing ChatGPT event type" | "Missing response text" | "Missing ChatGPT text"
        | "Missing ChatGPT message content" =>
            "The reply did not match the expected response format.",
        "Empty or oversized ChatGPT response" => "The reply was empty or exceeded 128 KiB.",
        "Response was too long" | "ChatGPT output exceeds 128 KiB" | "ChatGPT event too large"
        | "ChatGPT service response too large" | "ChatGPT stream exceeds 4 MiB" =>
            "The response exceeded the size limit.",
        "The proposal falls outside the selected request type" =>
            "The proposed action is outside the selected assistant mode.",
        "Ask for a smaller proposal" => "The reply exceeds eight operations or 16 assumptions.",
        "Choose an editable block" => "The proposed resize requires an editable box.",
        "Only editable pins have shanks" => "The proposed resize requires an editable pin.",
        _ if message.starts_with("Check ") && message.ends_with(
            " in Filaments → Inventory. Choose its latest active revision on an available spool."
        ) => "The selected filament revision is no longer available in Inventory.",
        "No selected part" | "Part no longer exists" | "Part is missing from this plate" =>
            "Select an existing part on this plate.",
        _ if first.starts_with("Use plain text up to ") && first.ends_with(" bytes") =>
            "Text was empty, too long or contained invalid characters.",

        // Local projects, imports and handoff.
        "Open a project" => "This action requires an open project.",
        "project is open in another editor" => "The project is open in another editor.",
        "Project moved while opening" | "Project folder was replaced"
        | "Another project now occupies that folder" => "The project location changed. Refresh Projects.",
        "branch or checkpoint changed externally; reopen the project" =>
            "The branch or checkpoint changed externally. Reopen the project.",
        "Model exceeds 64 MiB" | "Source exceeds 64 MiB" | "3MF exceeds 64 MiB" =>
            "The file exceeds the 64 MiB limit.",
        "3MF expands beyond 384 MiB" | "3MF metadata exceeds 64 MiB" =>
            "The expanded 3MF exceeds 384 MiB or its metadata exceeds 64 MiB. Export fewer parts.",
        "3MF XML token exceeds 1 MiB" | "3MF expanded size mismatch" =>
            "The 3MF contains invalid or oversized data.",
        "This STL exceeds 1,000,000 triangles" | "This 3MF exceeds 1,000,000 triangles"
        | "This STEP exceeds 1,000,000 triangles" =>
            "The import exceeds 1,000,000 triangles. Simplify the model or import fewer parts.",
        "A STEP solid is invalid or requires more than 1,000,000 triangles" =>
            "A STEP solid is invalid or requires more than 1,000,000 triangles.",
        "The project exceeds 1,000,000 triangles across all plates" =>
            "The project exceeds 1,000,000 triangles. Remove parts or use a separate project.",
        "Color regions support up to 250,000 triangles per part" =>
            "Color regions support up to 250,000 triangles per part. Choose a simpler mesh or one color.",
        "Empty mesh or triangle budget exceeded" =>
            "The mesh is empty or exceeds the triangle limit.",
        "STEP adapter unavailable" | "Missing or incompatible STEP runtime DLLs"
        | "Install the Open CASCADE runtime for STEP import" =>
            "The STEP converter or runtime is unavailable.",
        "Cannot parse this STEP file" | "Incomplete STEP assembly or no transferable solids" =>
            "The STEP file could not be read as transferable solids.",
        "Invalid 3MF archive" | "Inconsistent 3MF archive headers"
        | "Invalid 3MF XML" | "Missing 3MF package footer" =>
            "The 3MF archive is incomplete or invalid.",
        "Expected an ASCII STL solid or a complete binary STL" | "Malformed binary STL"
        | "Incomplete ASCII STL" => "The STL data is incomplete or invalid.",
        "The plate is empty" | "Choose 1–36 nonempty plates" => "Select one to 36 nonempty build plates.",
        "Choose at most 32 filament revisions" | "Choose at most 32 filament revisions across all selected plates" =>
            "The selection exceeds 32 filaments.",
        "Geometry exceeds nominal printer envelope" => "The model exceeds the printer's build volume.",
        "Export checksum changed; generate a fresh export" | "export has changed; generate a fresh copy" =>
            "The file checksum differs from the export receipt.",
        "The 3MF is saved" => "The file was saved. Reopen the project to recover its receipt.",
        "Could not launch Studio" => "Studio failed to launch. Check the executable in Studio settings.",
        "This branch was already restored or changed" => "Refresh the list of deleted branches.",
        "The branches have multiple common bases" => "Choose a branch with a single merge base.",
        "The branches changed" | "Main changed" | "The destination changed" =>
            "The project changed. Review the operation again.",
        "Could not restore the original checkout" =>
            "Could not restore the original checkout. Reopen the project.",
        "The original branch changed" =>
            "The project changed. Review the operation again.",
        "The merge was saved" => "The merge was saved. Reopen the project to refresh it.",
        _ if first.ends_with("' has a draft or pending imports") =>
            "Save the branch draft and pending imports as a checkpoint first.",
        _ if first.ends_with("' is open in another worktree") =>
            "The branch is open in another worktree.",
        _ if first.starts_with("Switch to another branch before deleting '") =>
            "Switch away from the branch before deleting it.",
        _ if first.starts_with("All checkpoints from '") && first.ends_with("' are already part of main") =>
            "All branch checkpoints are already on main.",
        _ if first.starts_with("All checkpoints from '") && first.contains("' are already part of '") =>
            "The destination already includes all checkpoints from this branch.",
        "Choose two different branches to merge" => "Choose two different branches to merge.",
        _ if first.starts_with("A local file already occupies '") =>
            "A local file blocks the merge. Move the file first.",
        _ if first.starts_with("Git: ") => "A local Git operation failed.",
        _ if first.starts_with("Studio exited immediately (") => "Studio exited immediately after launch.",
        _ if first.starts_with("A branch or tag named '") && first.ends_with("' already exists") =>
            "A branch or tag already uses this name.",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistant::Request;
    use anyhow::{anyhow, Result};
    use serde_json::{json, Value};

    #[test]
    fn blocked_branch_operations_explain_recovery_without_names() {
        for msg in [
            "'private' has a draft or pending imports. Save a checkpoint on that branch first.",
            "All checkpoints from 'private' are already part of main",
            "All checkpoints from 'private' are already part of 'private-destination'",
            "Switch to another branch before deleting 'private'",
            "A local file already occupies '/private'. Move it before merging.",
            "'private' is open in another worktree. Switch that worktree to a different branch first."
        ] {
            let reason = explain(&anyhow!(msg));
            assert_ne!(reason, UNKNOWN);
            assert!(!reason.contains("private"));
        }
    }

    #[test]
    fn unknown_messages_and_typed_causes_cannot_echo_private_context() {
        let private = "contact@example.invalid /private/shelf. HTTP 429 · details";
        assert_eq!(explain(&anyhow!(private)), UNKNOWN);
        let io = std::io::Error::new(ErrorKind::PermissionDenied, private);
        let error = anyhow::Error::new(io).context(format!("While opening {private}"));
        assert_eq!(explain(&error), "The operating system denied access.");
        let malformed = serde_json::from_str::<usize>(&json!(private).to_string()).unwrap_err();
        assert_eq!(
            explain(&malformed.into()),
            "JSON was incomplete, malformed or incompatible."
        );
    }

    #[test]
    fn triangle_limit_logs_the_recovery_without_filenames() {
        let mut bytes = vec![0u8; 84 + 1_000_001 * 50];
        bytes[80..84].copy_from_slice(&1_000_001u32.to_le_bytes());
        let detail = layerwork_domain::import_stl(&bytes, 1.).unwrap_err();
        for detail in [
            detail,
            "This 3MF exceeds 1,000,000 triangles. /private/model.3mf".into(),
            "This STEP exceeds 1,000,000 triangles. /private/model.step".into(),
        ] {
            let failure = anyhow!(detail).context("While reading /private/model");
            assert_eq!(
                explain(&failure),
                "The import exceeds 1,000,000 triangles. Simplify the model or import fewer parts."
            );
        }
    }

    #[test]
    fn adapter_details_do_not_enter_the_reason() {
        for reason in HEADLINES {
            assert_eq!(explain(&anyhow!("{reason} HTTP 403 · private_id")), *reason);
        }
        let error = anyhow!(
            "ChatGPT usage limit reached. Open Manage usage to review your plan or app limit. HTTP 429 · private_code · private_id"
        );
        assert_eq!(
            explain(&error),
            "ChatGPT usage limit reached. Check Manage usage."
        );
        let error =
            anyhow!("A branch or tag named 'private' already exists. Choose a different name.");
        assert_eq!(explain(&error), "A branch or tag already uses this name.");
        assert_eq!(
            explain(&anyhow!("Plate 3 · The plate is empty")),
            "Select one to 36 nonempty build plates."
        );
    }

    #[test]
    fn studio_launch_failure_preserves_the_cause_without_the_private_path() {
        let failure =
            anyhow!("Could not launch Studio. Locate the executable and retry the saved export")
                .context("/private/design.3mf was saved. Studio launch failed");
        assert_eq!(
            explain(&failure),
            "Studio failed to launch. Check the executable in Studio settings."
        );
    }

    #[test]
    fn access_failures_and_stale_selections_need_distinct_recovery() {
        let locked =
            anyhow!("Unlock the desktop keyring or start a Secret Service session and retry.");
        let identity = anyhow!("ChatGPT did not accept the current grant. HTTP 401 · private_id");
        let stale =
            anyhow!("The project or inventory changed. Press Send to use the latest details.");
        assert!(explain(&locked).contains("protected ChatGPT account store"));
        assert!(explain(&identity).contains("Sign in again"));
        assert!(explain(&stale).contains("selection changed"));
    }

    #[test]
    fn distinguish_input_checks_from_malformed_replies_and_wrong_mode() -> Result<()> {
        let blocked = Request::capture_label("Read /private/label", &[], &[])
            .err()
            .unwrap();
        assert!(explain(&blocked).contains("privacy check"));
        let request = Request::capture_label("Read this", &["front".into()], &["hash".into()])?;
        let malformed = request.read_label("unparsed chat").err().unwrap();
        assert_eq!(
            explain(&malformed),
            "The assistant did not return one JSON object."
        );
        let partial = request
            .read_label(r#"{"request_id":"private""#)
            .err()
            .unwrap();
        assert_eq!(
            explain(&partial),
            "The assistant returned a truncated reply."
        );
        let incompatible = request.read_label(r#"{"private":"label"}"#).err().unwrap();
        assert_eq!(
            explain(&incompatible),
            "The assistant returned an unsupported label response."
        );
        assert!(!format!("{incompatible:#}").contains("private"));
        let packet: Value = serde_json::from_str(&request.text)?;
        let response = json!({
            "request_id":packet["request_id"],"source_sha256":packet["source_sha256"],
            "rationale":"private label text","assumptions":[],"affected_ids":[],
            "operations":[{"tool":"prepare_export"}]
        });
        let wrong_mode = request.read_label(&response.to_string()).err().unwrap();
        assert_eq!(
            explain(&wrong_mode),
            "The proposed action is outside the selected assistant mode."
        );
        Ok(())
    }

    #[test]
    fn expired_inventory_selection_omits_the_spool_name() {
        let error = anyhow!("Check Private. Spool in Filaments → Inventory. Choose its latest active revision on an available spool.");
        assert_eq!(
            explain(&error),
            "The selected filament revision is no longer available in Inventory."
        );
    }

    #[test]
    fn only_canonical_pattern_positions_keep_their_number() {
        let budget = "Solid operation exceeds the detail budget.";
        for n in 1..=16 {
            let expected = format!("Pattern position {n} · {budget}");
            let err = anyhow!("{expected} Simplify one of the inputs. /private/file")
                .context("Private project and request");
            assert_eq!(explain(&err), expected);
        }
        for n in ["0", "17", "0001", "+2", "9999"] {
            assert_eq!(explain(&anyhow!("Pattern position {n} · {budget}")), budget);
        }
        for msg in [
            "Pattern position private · Solid operation exceeds the detail budget.",
            "Pattern position 3 · /private/model.stl",
            "Pattern position 2 · Solid operation exceeds the detail budget /private/file",
            "Pattern position 5 · Solid operation failed: private mesh details",
            "Pattern position 7 · Pattern position 6 · Solid operation exceeds the detail budget.",
        ] {
            assert_eq!(explain(&anyhow!(msg)), UNKNOWN);
        }
        assert_eq!(
            explain(&anyhow!("Plate 2 · Pattern position 16 adds no material")),
            "Pattern position 16 adds no material."
        );
        let input = "Pattern position 2 · Solid input exceeds the triangle limit.";
        assert_eq!(
            explain(&anyhow!("{input} private count and allowance")),
            input
        );
        assert_eq!(
            explain(&anyhow!(
                "Solid result exceeds the triangle limit. private count"
            )),
            "Solid result exceeds the triangle limit."
        );
        let overlap = "Pattern position 1 · The joined feature needs to overlap the part.";
        assert_eq!(explain(&anyhow!("{overlap} private context")), overlap);
        assert_eq!(
            explain(&anyhow!(
                "Pattern position 4 · Solid result exceeds the detail budget or has open edges"
            )),
            "Pattern position 4 · Solid result exceeds the detail budget or has open edges."
        );
    }

    #[test]
    fn rejected_join_omits_placement_details() {
        let err = anyhow!(layerwork_domain::JOIN_REQUIRES_OVERLAP)
            .context("Step 6 · Move toward −Z (gap 4.000 mm).");
        assert_eq!(
            explain(&err),
            "The joined feature needs to overlap the part."
        );
    }

    #[test]
    fn collapsed_face_diagnostic_omits_private_context() {
        let error = anyhow!("Pattern position 3 · Degenerate triangle. private geometry")
            .context("Step 2 in a private project");
        assert_eq!(explain(&error), "Degenerate triangle.");
    }

    #[test]
    fn mesh_resize_rejection_identifies_the_unsupported_edit() -> Result<()> {
        use crate::{assistant::Input, workbench::Bench};
        let tmp = tempfile::tempdir()?;
        let mut bench = Bench::create(&tmp.path().join("private"), false, tmp.path())?;
        let stl =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/spice-rack.stl");
        let imported = bench.import_preview(&stl, 0.5, Default::default(), &Default::default())?;
        bench.accept(imported)?;
        let before = bench.design.bytes()?;
        let input = Input {
            prompt: "Resize this part".into(),
            ..Default::default()
        };
        let request = Request::capture(&bench, &input, 0, &[])?;
        let packet: Value = serde_json::from_str(&request.text)?;
        let id = &packet["project"]["parts"][0]["id"];
        for (operation, step, reason) in [
            (
                json!({"tool":"resize_box","id":id,"size_mm":[50,30,10]}),
                "Proposed resizing a box",
                "The proposed resize requires an editable box.",
            ),
            (
                json!({"tool":"resize_pin","id":id,"shank_mm":8.8}),
                "Proposed resizing a pin",
                "The proposed resize requires an editable pin.",
            ),
        ] {
            let response = json!({
                "request_id":packet["request_id"], "source_sha256":packet["source_sha256"],
                "rationale":"private reply", "assumptions":[], "affected_ids":[id],
                "operations":[operation,{"tool":"remove","id":id}]
            });
            let mut proposed = Vec::new();
            let error = request
                .interpret_with_progress(&bench, &response.to_string(), |step| proposed.push(step))
                .err()
                .unwrap();
            assert_eq!(proposed, [step]);
            assert_eq!(explain(&error), reason);
        }
        assert_eq!(bench.design.bytes()?, before);
        Ok(())
    }

    #[test]
    fn incomplete_message_and_empty_response_have_distinct_reasons() {
        for failure in [
            "Missing response text",
            "Missing ChatGPT text",
            "Missing ChatGPT message content",
        ] {
            assert_eq!(
                explain(&anyhow!("{failure}. private details")),
                "The reply did not match the expected response format."
            );
        }
        let error = anyhow!("Empty or oversized ChatGPT response");
        assert_eq!(explain(&error), "The reply was empty or exceeded 128 KiB.");
    }

    #[test]
    fn distinguish_local_cancellation_from_interrupted_service() {
        let stop = std::sync::atomic::AtomicBool::new(true);
        let error = layerwork_import::read_cancellable(std::path::Path::new("unused"), 1., &stop)
            .unwrap_err();
        assert_eq!(explain(&error.context("Opening private file")), CANCELED);
        let incomplete = anyhow!("ChatGPT stopped before completing the response");
        assert_eq!(
            explain(&incomplete),
            "The ChatGPT response ended before completion."
        );
    }
}
