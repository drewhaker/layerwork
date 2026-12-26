class Layerwork < Formula
  desc "Design 3D prints, track revisions and prepare build plates for Bambu Studio"
  homepage "https://github.com/mahaker1219/layerwork"
  url "https://github.com/mahaker1219/layerwork.git", tag: "0.11.0"
  license "Apache-2.0"

  depends_on "cmake" => :build
  depends_on "rust" => :build
  depends_on "opencascade"

  uses_from_macos "git"

  on_macos do
    depends_on arch: :arm64
    depends_on macos: :sequoia
  end

  on_linux do
    depends_on "pkgconf" => :build
    depends_on "libxcursor"
    depends_on "libxi"
    depends_on "libxkbcommon"
    depends_on "libxrandr"
    depends_on "mesa"
    depends_on "wayland"
  end

  def fetch
    system "cargo", "fetch", *std_cargo_fetch_args
  end

  def install
    # Keep local builder names and Cargo cache paths out of Rust diagnostics.
    sources = { buildpath => "/build/layerwork", Pathname(ENV.fetch("CARGO_HOME")) => "/build/cargo" }
    sources.each do |source, destination|
      [source, source.realpath].uniq.each do |path|
        ENV.append "CARGO_ENCODED_RUSTFLAGS", "--remap-path-prefix=#{path}=#{destination}", "\x1f"
      end
    end
    system "cargo", "install", *std_cargo_args(path: "crates/app"), "--no-track"

    occt = Formula["opencascade"]
    system "cmake", "-S", "crates/import/step", "-B", "build-step",
                    "-DCMAKE_PREFIX_PATH=#{occt.opt_prefix}",
                    "-DCMAKE_INSTALL_RPATH=#{occt.opt_lib}",
                    *std_cmake_args(install_prefix: bin)
    system "cmake", "--build", "build-step"
    system "cmake", "--install", "build-step"

    pkgshare.install "crates/import/tests/fixtures/blocks.step"
    doc.install "docs/dependency-licenses.csv", "docs/licenses", "docs/homebrew.md"

    if OS.mac?
      system "python3", "-B", "packaging/homebrew/mac_app.py", prefix
      bin.install_symlink (prefix/"Layerwork.app/Contents/MacOS").children
    else
      inreplace "packaging/layerwork.desktop" do |s|
        s.gsub! "Exec=layerwork", "Exec=#{opt_bin}/layerwork"
        s.gsub! "Icon=layerwork", "Icon=#{opt_share}/icons/hicolor/scalable/apps/layerwork.svg"
      end
      (share/"applications").install "packaging/layerwork.desktop"
      (share/"icons/hicolor/scalable/apps").install "packaging/layerwork.svg"
      (share/"icons/hicolor/256x256/apps").install "packaging/layerwork.png"
    end
  end

  test do
    ENV["XDG_DATA_HOME"] = (testpath/"data").to_s
    assert_equal version.to_s, shell_output("#{bin}/layerwork --version").strip
    assert_predicate bin/"layerwork-step", :executable?
    if OS.mac?
      assert_path_exists prefix/"Layerwork.app/Contents/Resources/Layerwork.icns"
      system "plutil", "-lint", prefix/"Layerwork.app/Contents/Info.plist"
    else
      assert_path_exists share/"icons/hicolor/scalable/apps/layerwork.svg"
      assert_match "Exec=#{opt_bin}/layerwork", (share/"applications/layerwork.desktop").read
    end
    system bin/"layerwork", "new", "Tray"
    system bin/"layerwork", "import", "Tray", pkgshare/"blocks.step", "1", "--apply"
    system bin/"layerwork", "commit", "Tray", "Imported STEP assembly"
    assert_match "2 parts", shell_output("#{bin}/layerwork inspect Tray")
  end
end
