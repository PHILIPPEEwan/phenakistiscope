# Audio fixtures

Half a second of silence, tagged like real music files, for the tests in `tests/music.rs`. They were made with FFmpeg:

```sh
common="-f lavfi -i anullsrc=r=8000:cl=mono -t 0.5 -fflags +bitexact -flags +bitexact"
ffmpeg $common -c:a libmp3lame -b:a 8k -id3v2_version 3 -write_id3v1 0 \
  -metadata artist="Jan Morgenstern" -metadata album="Elephants Dream" \
  -metadata title="The Wires" -metadata track="1/7" -metadata date="2006" tagged.mp3
ffmpeg $common -c:a flac \
  -metadata ARTIST="Nine Inch Nails" -metadata ALBUM="The Slip" -metadata TITLE="999,999" \
  -metadata TRACKNUMBER="1" -metadata DISCNUMBER="1" -metadata DATE="2008" tagged.flac
ffmpeg $common -c:a libvorbis -q:a 0 \
  -metadata ARTIST="Kevin MacLeod" -metadata ALBUMARTIST="Various Artists" \
  -metadata ALBUM="Sampler" -metadata TITLE="Sneaky Snitch" -metadata TRACKNUMBER="4" tagged.ogg
ffmpeg $common -c:a libmp3lame -b:a 8k -id3v2_version 0 -write_id3v1 0 -map_metadata -1 untagged.mp3
```

The tags only name real albums: the files contain no music.
