//! The videos (the DirectShow ASF player).

game_functions! {
    /// Creates DirectShow's multimedia stream (CoCreateInstance) for a video.
    sure 0x0043_6940 untyped create_video_stream;
    /// The only video player: plays an ASF file into a DirectDraw surface until its end or a key.
    sure 0x0043_6ae0 untyped play_video;
    /// The AVIFile video player; dead code (never called).
    sure 0x0045_d240 untyped play_avi_file;
    /// Picks a video (.avi -> .asf), stops Miles around it, calls play_video.
    sure 0x0045_d620 untyped play_video_file;
}
