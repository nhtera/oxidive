cask "oxidive" do
  version "0.10.3"
  sha256 "877d327ed1e7193a27b737ee67d08cfe2566768e30a554bd102f39a0341091fe"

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
