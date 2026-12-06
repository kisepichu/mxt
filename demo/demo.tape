" The README demo (docs/demo.gif); record.sh records it after login.tape.
set size 100x24
set typing 80ms
set pause 800ms
set timeout 20s
run ./mxt.sh
wait /Discord / Alice
sleep 1500ms

" The newest unread room; reply to Alice.
> ]u
wait /any idea
sleep 700ms
> r
> try `.as_ref()` first, the field is a Cow now<CR>
> <Esc><Esc>
" Long enough for the key strip to clear before the next room.
sleep 800ms

" The next unread room: join a reaction, then open the thread.
> ]u
wait /Standup moved
> k
> g2
> <CR>
wait /post a variant
sleep 1200ms
> q

" The rooms with unread mentions.
> <Space>m
sleep 400ms
> <CR>
wait /review the README
> i
> on it, after lunch<CR>
> <Esc><Esc>
sleep 1200ms
