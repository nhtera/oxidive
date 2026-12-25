cask "oxidive" do
  version "0.12.36"
  sha256 "b55abdfff13590210af3ff22ed4c023ba10eaa54ef66dfe9fd4e9b1385b7b730"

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
