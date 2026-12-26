# The small card: its slides, and that a click opens the conversation.
agent start </dev/null; sleep 1
say "remind me in 2 hours to water the plants"
ev 'desktops()[0].widgets().forEach(function(w){ w.remove() })'; sleep 1
ev 'desktops()[0].addWidget("app.linkagent.widget", 32, 416, 416, 368)'; sleep 3; shot card
mouse move:396,610 wait:300 click wait:1300; shot slide
mouse move:300,520 wait:300 click wait:1500; shot opened
agent stop
