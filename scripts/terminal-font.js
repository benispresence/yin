// Shows this window of the Mac's Terminal in the font that comes with Yin. Nothing is
// installed and other windows stay as they are: macOS forgets the font at the next login.
// osascript -l JavaScript scripts/terminal-font.js TTY FONTFILE    prints what it was before
// osascript -l JavaScript scripts/terminal-font.js TTY NAME SIZE   puts that back
ObjC.import("Foundation");
ObjC.bindFunction("CTFontManagerRegisterFontsForURL", ["bool", ["id", "int", "void *"]]);

function run([tty, font, size]) {
  for (const window of Application("Terminal").windows()) {
    for (const tab of window.tabs()) {
      if (tab.tty() !== tty) continue;
      const before = `${tab.fontName()} ${tab.fontSize()}`;
      if (size) {
        tab.fontName = font;
        tab.fontSize = Number(size);
        return "";
      }
      const session = 3;
      $.CTFontManagerRegisterFontsForURL($.NSURL.fileURLWithPath(font), session, null);
      tab.fontName = "DepartureMono-Regular";
      // The letters are made of pixels, which are sharp at 11 points and at twice that.
      tab.fontSize = tab.fontSize() > 16 ? 22 : 11;
      return before;
    }
  }
}
