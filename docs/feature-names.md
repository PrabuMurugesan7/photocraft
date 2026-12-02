# Feature naming

PhotoCraft names its own raw-processing workspace **RAW Develop**, the adjustment **RAW Develop Filter**, and its raw preferences **RAW Defaults**. All 34 shipped non-English catalogs use the new keys and localized labels.

## Compatibility boundary

The `filter.cameraRaw` command, raw preference IDs, Rust type names and serialized settings remain stable. Existing documents retain their own saved filter names. New filters get the neutral display name.

Adobe Camera Raw PSD/action descriptor class names, XMP namespaces and the settings-file compatibility descriptions are unchanged. Import/export mapping code and attribution are unchanged.

A Photoshop action's step name is stored in the action file, so a saved Camera Raw step keeps Photoshop's "Camera Raw Filter" wording and a loaded action round-trips unchanged. Only PhotoCraft's own step labels, menus and windows say RAW Develop Filter.

## Validation before readiness

Review menu and dialog layout in the supported interfaces, run the engine/UI tests and the existing PSD/action/XMP round-trip tests, and complete the normal platform gates. This is a feature naming change, not a legal determination.

The catalog cleanup removes 136 dormant rows for branded composer labels, PDF presets, old Photoshop defaults and the unused raw-opening label. No active non-localization call sites use those keys. Current PhotoCraft defaults and required compatibility descriptions remain intact. Regression guards cover production Rust display literals and catalog keys; explicit exceptions document interchange descriptions and identifiers.

## View transform

PhotoCraft's own names for showing a scene-linear document through a filmic display rendering (View › View Transform; `view.viewTransform.*`):

- **View Transform**: the submenu. "View transform" is the descriptive term several unrelated colour tools use for this.
- **SDR Video (sRGB Display)**, **SDR Video (Rec.709 Display)**, **SDR Video (P3-D65 Display)**: the renderings, named by the display standard they target (interchange names, rule 3 of the naming standard).

The rendering is the ACES 2.0 Output Transform. "ACES" is the Academy's name for its system, so it stays out of the labels; help text and docs may say factually that these are the ACES 2.0 output transforms. Checked 2026-12-02 against the naming standard's list only; no register search was run, so the labels avoid the name instead.

## Video timeline paint layers

PhotoCraft's own names for showing a layer on some frames of the video timeline only:

- **Frame Range**: the frames a layer shows on (Layer › Frame Range; `layer.frameRange.*`; `Layer::span` in code).
- **New Layer for This Frame**, **Start at Playhead**, **End at Playhead**, **Split at Playhead**, **Show on Every Frame**: the Frame Range menu's items.
- **Open Image Sequence…**: File › Open Image Sequence…, a numbered run of images opened as one video layer.

## Clone Source frames

PhotoCraft's own names for cloning from another frame of a video timeline (Window › Clone Source, the Frame group, shown while the document has a timeline):

- **Frame Offset**: frames from the painted frame to the one a stroke samples; −1 clones from the previous frame (`cloneSource.set` `frameOffset`).
- **Hold Source Frame**: always sample the frame the source was set on (`holdFrame`).

## Layered OpenEXR export

- **Layers to OpenEXR…**: File › Export › Layers to OpenEXR… (`file.export.layersToExr`), every layer of an RGB document as one part of a multi-part OpenEXR file, with an optional first part named **Merged** holding the whole document. OpenEXR is the format's own name.

## Large brush preview

- **Preview Large Brush Strokes on the GPU**: Preferences › Performance (`performance.largeBrushGpuPreview`, on by default). While a round brush of 400 px or more paints a visible pixel layer of an RGB document drawn by the GPU canvas, the GPU paints the stroke's preview and the stroke's pixels are sent to the GPU once, when it ends; the committed pixels are the same with it off.
