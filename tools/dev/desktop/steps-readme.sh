# The picture of the widget in the README: a conversation with made-up sentences, beside the small card.
agent start </dev/null; sleep 1
say "hows my batery"
say "remnd me in 2 hurs to water the plants"
say "how hot is my laptp" 2
ev 'desktops()[0].widgets().forEach(function(w){ w.remove() })'; sleep 1
ev 'desktops()[0].addWidget("app.linkagent.widget", 32, 416, 416, 368)'; sleep 3
mouse move:396,610 wait:300 click wait:1800; shot readme
agent stop
