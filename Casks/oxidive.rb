cask "oxidive" do
  version "0.10.0"
  sha256 "f0efe2f39e5684cb7fa87de9d7edc7f0bf0621bb89da5f8855e37168ff35fa1d"

  url "https://github.com/nhtera/oxidive/releases/download/v#{version}/Oxidive-#{version}.dmg"
  name "Oxidive"
  desc "Tell your Mac what to do, by voice or by typing, and watch it happen"
  homepage "https://github.com/nhtera/oxidive"

  depends_on macos: ">= :sonoma"
  depends_on arch: :arm64

  app "Oxidive.app"

  zap trash: [
    "~/Library/Application Support/Oxidive",
    "~/Library/Logs/Oxidive",
    "~/Library/Preferences/dev.nhtera.oxidive.plist",
  ]
end
