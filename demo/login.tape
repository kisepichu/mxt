" Logs the demo account in, so that demo.tape starts with a saved session.
set size 100x24
set typing 5ms
set timeout 60s
run ./mxt.sh
wait /Password:
> demo-password<CR>
wait /No room open
> :q<CR>
