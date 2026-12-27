# Reviewing photos and video stills

Saved photos and [phone transfers](#take-a-photo-with-a-phone) work through the same photo picker on all three platforms. Webcam capture and video frame selection require Linux. On Windows or macOS, save the frame as a still image first.

Open the paperclip in **Assistant** for design references or **Filaments → Scan** for filament packaging. Each has its own set of attachments.

- **Choose photos** adds one or more files from your computer. On Ubuntu, hold Ctrl to select several files in one folder.
- **Phone camera** lets you [take or choose multiple pictures](#take-a-photo-with-a-phone) with one QR code.
- **Take photo** captures a single still on Linux. If more than one camera appears, choose one to take the photo.
- **Video frames** opens the frame controls on Linux. Choose a video, set timestamps and select **Attach selected frames**.

Select a thumbnail in **Review photos**. Choose **Crop** and drag across the area you want to keep. Drag a corner to resize the crop or drag inside it to move it. Choose **Done cropping** to keep the selection or **Reset crop** to restore the full image. Each photo keeps its own crop. **Remove** drops just the selected photo. **Add photos** returns to the source choices.

In a project, type your question below the photos. **Send** submits your message with the selected crops and [project details](chatgpt.md#what-leaves-the-computer). **Back** takes the message and attachments back to the Assistant, where **Enter** or the send arrow submits them immediately.

In the [filament scanner](evidence/kiln-scan.png), **Send** sends the selected crops and scan instructions separately from your project. Check the printed values on the [review screen](evidence/kiln-stock.png) before saving.

For a color estimate, include a clear view of the filament or its swatch. A printed hex code takes priority, followed by a recognized color name. Otherwise the selected provider can point to the filament or swatch in one of the crops. Layerwork checks the nearby pixels locally and shows the photo number beside the estimate. The box background can mislead the scanner, and lighting can change the result. Correct the color with the swatches or hex field before saving. The estimate stays separate from the printed claims.

Manage the account and model in **Settings**.

Layerwork prepares media locally. Opening a file, taking a webcam photo or selecting
a frame makes no network request. **Phone camera** starts a temporary
transfer on your local network. Before sharing a still, check the preview
for faces, labels, reflections and addresses. Cropping and metadata removal
cannot hide information that remains visible in the picture.

| Source | Limits and behavior |
| --- | --- |
| JPEG, PNG or WebP | Up to 16 MiB, 8,192 pixels per side and 16 million pixels. Layerwork applies orientation before showing the crop and places transparent pixels on white. |
| MP4, MOV, MKV, WebM or AVI | Up to 512 MiB, 30 minutes, 4,096 pixels per side and 16 million pixels. Codec support depends on the installed FFmpeg build. |
| Camera | One silent still from a selected Linux V4L2 video device. Checking which devices are available only reads their file information. |
| Phone camera | Up to eight photos in a single transfer. The browser converts them to JPEGs up to 2,048 pixels on the longer side, resizing large selections to fit within 8 MiB total. The original filenames and camera metadata stay on your phone. |
| All attachments | Up to eight photos or selected frames and 64 million pixels in total before cropping. The combined JPEGs sent to the provider can be up to 16 MiB. |
| Video stills and V4L2 camera captures | Up to 1,920 pixels on the longer side, preserving aspect ratio. |
| Reviewed image | The selected region is re-encoded at JPEG quality 90, up to 2,048 pixels on the longer side and 8 MiB. Original file metadata, audio and unselected frames are excluded. |

Choose a regular local file. Symbolic links, device files, playlists, image
sequences and network URLs cannot be imported as media files.

## Measure a replacement knob

Choose **Add a reference** when creating a project, or open photos in the live Assistant and select **Measure a replacement knob locally**. The measurement sheet is local and works offline.

1. Add front and side views. Select each thumbnail to mark its view and crop. **Retake this photo** removes that view and opens the picker again. Cropping clears that photo’s annotations.
2. Choose **Green · known distance**. Click two endpoints on a ruler or a known part dimension in the same plane as the part. Enter the distance in millimeters. Calibrate each view independently.
3. Choose **Yellow · measure**, select a dimension and click two new points. Choose **Use estimate** to copy it into the drawing. Repeat for other dimensions or type them directly. A new pair of clicks replaces the selected line.
4. Check the diameter, height and shaft opening with calipers. The sheet asks for a missing shaft opening and keeps unconfirmed values marked uncertain. A perspective photo can distort scale. Confirm each value and choose **Approve dimensions and open CAD** for a round knob with a circular through bore. Review the CAD preview before applying it.

Approval clears the request photos and uses the dimensions locally. **Back** keeps the draft. In measurement mode every image starts private. For an optional read-only question, check the sharing box on each crop you want the selected provider to see. **Send** includes only those crops, the chat and [project details](chatgpt.md#what-leaves-the-computer). The provider does not receive the drawing fields or annotation points. A successful answer clears this request, so keep a copy of measurements you need. After a model is applied, its geometry is part of project context for future requests.

## If Layerwork can’t read a photo reply

A reply error means the provider responded, but Layerwork could not turn the answer into a review. The project and shelf stay unchanged. Your message and crops remain available. Layerwork never sends them again automatically.

- **In Assistant**, ask one question or request one edit. Include the part, plate and a known measurement if you want a preview.
- **In Filaments**, use several views of one spool. Crop out other labels and keep the printed settings in focus. Check unknown fields against the package or choose **Enter manually**.

Check the attachments before sending again. A new request may use plan credits. If [debug logs](debug-logs.md) were on, **Chats → Steps** distinguishes a truncated reply from unsupported fields. Layerwork leaves rejected answer text and image data out of those diagnostics.

## Take a photo with a phone

Use a trusted private network. The phone and computer need to be on the
same IPv4 subnet. The computer can use Ethernet while the phone uses Wi-Fi.
No phone app, account, internet connection or shared folder is needed.

1. Select **Phone camera**. If several connections appear, choose the one your phone shares.
2. Scan the QR code with the phone’s camera and open the link in its browser. Allow local network access if prompted.
3. On the [phone page](evidence/kiln-phone.png), tap **Take photo** or **Choose from library**. Select several pictures together or tap **Add more → Take another photo**. The page shows how many pictures still fit alongside your existing attachments.
4. [Check your photos](evidence/kiln-phone-review.png). Tap a thumbnail to see the preview. **Retake** replaces that photo and **Remove** drops it from the selection.
5. Tap **Send … to computer** on your phone. Wait for the [transfer confirmation](evidence/kiln-phone-sent.png), then review the thumbnails and crops on your computer before sending your chat or label scan.

The code works for one successful transfer and expires after three minutes.
**Stop phone camera** or leaving the picker closes the receiver. Start again
for another transfer. If the link does not open, check the selected network,
guest Wi-Fi isolation, VPN routing and whether the computer’s firewall allows
Layerwork on that private network. If the browser cannot open a photo, try
a smaller JPEG.

Keep the QR code private. It contains the key the browser uses to encrypt
the photos. The page loads over local HTTP, so someone who can change traffic
on the network could replace the page. On public or untrusted networks,
use **Choose photos** with a local file instead.

## Selecting the right frame

Choose a trim range and one to six different times within it. The start is
included and the end is excluded. Layerwork takes the first frame at or after
each time. For example, in a clip with five frames per second, choosing
225 ms normally yields the frame at 400 ms. Skipped frames and variable
frame rates can move it later. Review the actual timestamps and pictures.
If a choice lands beyond the last frame or two choices select the same
frame, adjust the times and try again.

The original is unchanged. Layerwork uses a private, temporary copy so edits
to the source after inspection cannot alter selected stills. Keep enough free
space in your temporary directory for a copy of the clip. Closing the last
preview using that copy releases its file.

## Troubleshooting on Ubuntu

Video and camera support use the Ubuntu packages `ffmpeg` and `util-linux`.
For a source installation, run `sudo apt install ffmpeg util-linux`. If a
camera fails, close other camera apps and check the device permissions.
Some drivers expose multiple entries, including ones that carry metadata
only. Try another entry or use a local photo instead.

Decode checks stop oversized inputs. Photos have a 15-second cooperative
deadline with cancellation checks around decoding, during input reads and
while compositing. Video inspection has a 30-second budget, and a group of
frames has 45 seconds. Each FFmpeg or FFprobe process is limited to 15 seconds
of elapsed time, 12 seconds of CPU time, 1.5 GiB of address space and 16 MiB
per output file. Cancellation stops and reaps a running worker. If processing
times out, retry with a shorter or lower-resolution clip.

## Checking a source build

Run `cargo test --locked -p layerwork-media -p layerwork-phone` on Ubuntu with the packages
above installed. The tests use generated pixels, including a clip with a
missing frame and one with a fractional frame rate. They check metadata
removal, valid and invalid crops, cancellation, trim boundaries and rejection
of invalid inputs. Phone receiver tests use loopback for pairing, expiry,
concurrent uploads, multi-photo batches and cancellation. The mobile browser
check in the source tree at `crates/phone/web/README.md` uses Chromium and
synthetic photos to verify the complete transfer. The tests do
not open a real camera or contact a provider.
