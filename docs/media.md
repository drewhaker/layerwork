# Reviewing photos and video stills

Open **Assistant → From photo** for a design reference or **Filaments → Scan** for filament packaging. Use the paperclip in the Assistant to add photos or frames. **Browse photo** attaches your selection. To choose video stills, select timestamps, then **Attach selected frames**. Adjust the yellow crop or remove any still you do not want to send.

**Send to ChatGPT** includes every attached still using its visible crop. For project chat, the arrow and Enter send the same way, with [project details](chatgpt.md#what-leaves-the-computer). **Filaments → Scan** sends a separate label request with its own photos. Check the printed values before saving a profile.

Layerwork prepares media locally. Opening a file, listing cameras or selecting
a frame makes no network request. Before sharing a still, check the preview
for faces, labels, reflections and addresses. Cropping and metadata removal
cannot hide information that remains visible in the picture.

| Source | Limits and behavior |
| --- | --- |
| JPEG, PNG or WebP | Up to 16 MiB, 8,192 pixels per side and 16 million pixels. Layerwork applies orientation before showing the crop and places transparent pixels on white. |
| MP4, MOV, MKV, WebM or AVI | Up to 512 MiB, 30 minutes, 4,096 pixels per side and 16 million pixels. Codec support depends on the installed FFmpeg build. |
| Camera | One silent still from a selected Linux V4L2 video device. Listing the devices reads their file information without opening a camera. |
| Video stills and camera captures | Up to 1,920 pixels on the longer side, preserving aspect ratio. |
| Reviewed image | The selected region is re-encoded at JPEG quality 90, up to 2,048 pixels on the longer side and 8 MiB. Original file metadata, audio and unselected frames are excluded. |

Choose a regular local file. Symbolic links, device files, playlists, image
sequences and network URLs cannot be imported as media files.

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

Run `cargo test --locked -p layerwork-media` on Ubuntu with the packages
above installed. The tests use generated pixels, including a clip with a
missing frame and one with a fractional frame rate. They check metadata
removal, valid and invalid crops, cancellation, trim boundaries and rejection
of invalid inputs. They do not open a real camera or contact a provider.
