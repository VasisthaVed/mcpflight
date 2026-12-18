# Homebrew formula for mcpflight (prebuilt binaries from GitHub Releases).
#
# This is the formula for a `homebrew-mcpflight` tap. To publish it:
#   1. create a repo named `homebrew-mcpflight` under your GitHub account,
#   2. copy this file to `Formula/mcpflight.rb` there,
#   3. users run: brew install VasisthaVed/mcpflight/mcpflight
#
# Checksums are the published v0.2.0 `checksums-sha256.txt` values; bump
# `version` and both sha256 digests together with every release.
class Mcpflight < Formula
  desc "Observability for MCP: capture, measure, and replay MCP traffic"
  homepage "https://github.com/VasisthaVed/mcpflight"
  version "0.2.0"
  license any_of: ["MIT", "Apache-2.0"]

  on_macos do
    on_arm do
      url "https://github.com/VasisthaVed/mcpflight/releases/download/v#{version}/mcpflight-v#{version}-aarch64-apple-darwin.tar.gz"
      sha256 "b02379183f2c230a72998db74dd4c07b022485ac9db18a981358c8e5ceba57e2"
    end
  end

  on_linux do
    on_intel do
      url "https://github.com/VasisthaVed/mcpflight/releases/download/v#{version}/mcpflight-v#{version}-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "c530b2fc078861101b692261d94c08cb04ea92c710b6197d6cecc272ba646547"
    end
  end

  def install
    bin.install "mcpflight"
    man1.install "mcpflight.1" if File.exist?("mcpflight.1")
    if File.directory?("completions")
      bash_completion.install "completions/mcpflight.bash" => "mcpflight"
      zsh_completion.install "completions/_mcpflight"
      fish_completion.install "completions/mcpflight.fish"
    end
  end

  test do
    assert_match "mcpflight #{version}", shell_output("#{bin}/mcpflight --version")
  end
end
