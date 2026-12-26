#!/bin/bash
# Draws the app's pages without a phone, into android/app/build/screens/.
# screens.sh                      all of them
# SCREENS=now,controls screens.sh  only these; the names are in the list of ScreensTest.screens()
exec "$(dirname "$(readlink -f "$0")")/gradle.sh" :app:testDebugUnitTest --tests app.linkagent.ScreensTest.screens
