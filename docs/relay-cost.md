# What the relay costs

Nothing, within Cloudflare's free plan, and the free plan has no card on file that could be charged: above its limits it
stops working until the next day. The limit that matters is 100,000 requests a day.

| What | Requests |
|---|---|
| Laptop connected all day | a few; its pings are answered without running the relay |
| A command from outside | about 2, plus 1 for every 20 messages from the laptop |
| Waiting for an answer in the open app | at most 3 a minute |

A hundred commands a day use about 0.3% of it. Messages are kept for at most one day.
