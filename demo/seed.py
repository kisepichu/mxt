#!/usr/bin/env python3
"""Fills a fresh homeserver with the rooms and messages of the README demo.

Usage: seed.py HOMESERVER_URL

`record.sh` starts the homeserver: Continuwuity with the server name
example.org, registration with the token below, and an admin account created
at startup, so that the demo account is not the first account and has no admin
room. The rooms look bridged: a bridge bot creates each with `m.bridge` state,
and its puppets talk in it. Rooms are seeded oldest first, since the room list
sorts by recent activity.
"""

import json
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid

SERVER_NAME = "example.org"
REGISTRATION_TOKEN = "demo"
PASSWORD = "demo-password"

homeserver = ""


def call(method, path, body=None, token=None, ok=(200,)):
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(homeserver + path, data=data, method=method)
    request.add_header("Content-Type", "application/json")
    if token:
        request.add_header("Authorization", f"Bearer {token}")
    try:
        with urllib.request.urlopen(request) as response:
            return response.status, json.loads(response.read() or b"{}")
    except urllib.error.HTTPError as error:
        payload = json.loads(error.read() or b"{}")
        if error.code in ok:
            return error.code, payload
        raise SystemExit(f"{method} {path}: {error.code} {payload}") from None


def quote(value):
    return urllib.parse.quote(value, safe="")


def wait_for_admin(seconds=60):
    """Waits until the server answers and its admin account exists: the
    server creates it after it starts listening."""
    path = f"/_matrix/client/v3/profile/{quote('@admin:' + SERVER_NAME)}"
    deadline = time.monotonic() + seconds
    while True:
        try:
            if call("GET", path, ok=(200, 404))[0] == 200:
                return
        except OSError:
            # Not listening yet, or the connection dropped.
            pass
        if time.monotonic() > deadline:
            raise SystemExit(f"{homeserver} did not create its admin account in {seconds} s")
        time.sleep(0.2)


class User:
    def __init__(self, localpart, name):
        self.id = f"@{localpart}:{SERVER_NAME}"
        self.name = name
        body = {"username": localpart, "password": PASSWORD}
        status, reply = call("POST", "/_matrix/client/v3/register", body, ok=(200, 401))
        if status == 401:
            body["auth"] = {
                "type": "m.login.registration_token",
                "token": REGISTRATION_TOKEN,
                "session": reply["session"],
            }
            status, reply = call("POST", "/_matrix/client/v3/register", body)
        self.token = reply["access_token"]
        self.put(f"/_matrix/client/v3/profile/{quote(self.id)}/displayname", {"displayname": name})

    def put(self, path, body):
        return call("PUT", path, body, self.token)[1]

    def post(self, path, body):
        return call("POST", path, body, self.token)[1]

    def create_room(self, name, members, bridge=None):
        state = []
        if bridge:
            state.append({"type": "m.bridge", "state_key": f"demo://{name}", "content": bridge})
        reply = self.post(
            "/_matrix/client/v3/createRoom",
            {
                "name": name,
                "preset": "private_chat",
                "invite": [member.id for member in members],
                "initial_state": state,
            },
        )
        room = reply["room_id"]
        for member in members:
            member.post(f"/_matrix/client/v3/join/{quote(room)}", {})
        return room

    def send(self, room, content, event_type="m.room.message"):
        path = f"/_matrix/client/v3/rooms/{quote(room)}/send/{event_type}/{uuid.uuid4().hex}"
        return self.put(path, content)["event_id"]

    def say(self, room, body, html=None, thread=None, mentions=()):
        content = {"msgtype": "m.text", "body": body}
        if html:
            content["format"] = "org.matrix.custom.html"
            content["formatted_body"] = html
        if mentions:
            content["m.mentions"] = {"user_ids": [user.id for user in mentions]}
        if thread:
            root, latest = thread
            content["m.relates_to"] = {
                "rel_type": "m.thread",
                "event_id": root,
                "is_falling_back": True,
                "m.in_reply_to": {"event_id": latest},
            }
        return self.send(room, content)

    def react(self, room, event, key):
        relation = {"rel_type": "m.annotation", "event_id": event, "key": key}
        return self.send(room, {"m.relates_to": relation}, "m.reaction")

    def read(self, room, event):
        self.post(f"/_matrix/client/v3/rooms/{quote(room)}/receipt/m.read/{quote(event)}", {})

    def mute(self, room):
        rule = {
            "actions": [],
            "conditions": [{"kind": "event_match", "key": "room_id", "pattern": room}],
        }
        self.put(f"/_matrix/client/v3/pushrules/global/override/{quote(room)}", rule)


def bridge(protocol, bot, direct=False):
    """`m.bridge` content as mautrix bridges write it, with only a protocol,
    so that mxt names the room `<protocol> / <room>`."""
    content = {
        "bridgebot": bot.id,
        "protocol": {"id": protocol.lower(), "displayname": protocol},
        "channel": {"id": uuid.uuid4().hex},
    }
    if direct:
        content["com.beeper.room_type.v2"] = "dm"
    return content


def pill(user):
    return f'<a href="https://matrix.to/#/{user.id}">{user.name}</a>'


def main():
    global homeserver
    if len(sys.argv) != 2:
        raise SystemExit("usage: seed.py HOMESERVER_URL")
    homeserver = sys.argv[1].rstrip("/")
    wait_for_admin()

    me = User("sam", "Sam")

    discordbot = User("discordbot", "Discord bridge bot")
    slackbot = User("slackbot", "Slack bridge bot")
    telegrambot = User("telegrambot", "Telegram bridge bot")
    signalbot = User("signalbot", "Signal bridge bot")

    alice = User("discord_alice", "Alice")
    ren = User("discord_ren", "Ren")
    bob = User("slack_bob", "Bob")
    carol = User("slack_carol", "Carol")
    dave = User("slack_dave", "Dave")
    mom = User("telegram_mom", "Mom")
    dad = User("telegram_dad", "Dad")
    yuki = User("signal_yuki", "Yuki")
    mia = User("mia", "Mia")
    noah = User("noah", "Noah")

    direct = {}

    # Read rooms.
    room = mia.create_room("Rust", [noah, me])
    noah.say(room, "Anyone tried the new let chains yet?")
    last = mia.say(room, "Yes, they clean up so many nested ifs")
    me.read(room, last)

    room = slackbot.create_room("#random", [bob, carol, dave, me], bridge("Slack", slackbot))
    dave.say(room, "Coffee machine on 3F is fixed ☕")
    last = carol.say(room, "Finally")
    me.read(room, last)

    room = signalbot.create_room("Yuki", [yuki, me], bridge("Signal", signalbot, direct=True))
    direct[yuki.id] = [room]
    yuki.say(room, "Thanks for the ramen recommendation 🍜")
    last = me.say(room, "Told you, the miso one is the best")
    me.read(room, last)

    room = discordbot.create_room("Ren", [ren, me], bridge("Discord", discordbot, direct=True))
    direct[ren.id] = [room]
    ren.say(room, "gg last night")
    last = me.say(room, "rematch on friday?")
    me.read(room, last)

    room = slackbot.create_room("Bob", [bob, me], bridge("Slack", slackbot, direct=True))
    direct[bob.id] = [room]
    bob.say(room, "Can you share the slides from today?")
    last = me.say(room, "Sent them to #design")
    me.read(room, last)

    # Muted: its count stays dim.
    room = telegrambot.create_room("Family", [mom, dad, me], bridge("Telegram", telegrambot))
    me.mute(room)
    mom.say(room, "Dinner on Sunday?")
    dad.say(room, "I'll bring the cake 🎂")
    mom.say(room, "Sam, are you coming?")

    # A native Matrix room with a mention of the demo account.
    room = mia.create_room("mxt", [noah, me])
    first = noah.say(room, "0.1.6 is out: :notify, who reacted, and <CR> opens threads")
    mia.react(room, first, "🎉")
    me.react(room, first, "🎉")
    me.read(room, first)
    mia.say(
        room,
        "Sam, could you review the README demo PR?",
        html=f"{pill(me)}, could you review the README demo PR?",
        mentions=[me],
    )

    # A Slack channel with a thread and reactions.
    room = slackbot.create_room("#design", [bob, carol, dave, me], bridge("Slack", slackbot))
    root = bob.say(
        room,
        "New onboarding mockups are up: three screens, dark theme first",
        html="New onboarding mockups are up: <b>three screens</b>, dark theme first",
    )
    bob.react(room, root, "🎨")
    carol.react(room, root, "👍")
    dave.react(room, root, "👍")
    reply = carol.say(room, "Love the second screen", thread=(root, root))
    reply = dave.say(room, "Can we try a lighter accent color?", thread=(root, reply))
    bob.say(room, "Sure, I'll post a variant tomorrow", thread=(root, reply))
    me.read(room, root)
    carol.say(room, "Standup moved to 10:30 today")

    # A Discord direct message, the newest: `]u` opens it first.
    room = discordbot.create_room("Alice", [alice, me], bridge("Discord", discordbot, direct=True))
    direct[alice.id] = [room]
    me.say(room, "pushed the fix for the sidebar")
    first = alice.say(room, "nice, pulling now")
    me.read(room, first)
    alice.say(
        room,
        "hmm, the build fails with\nerror[E0599]: no method named `as_str` found",
        html="hmm, the build fails with"
        "<pre><code>error[E0599]: no method named `as_str` found\n</code></pre>",
    )
    alice.say(room, "any idea? 🙏")

    me.put(f"/_matrix/client/v3/user/{quote(me.id)}/account_data/m.direct", direct)


if __name__ == "__main__":
    main()
