# LPM test lab. Start it with:  source ~/os-project/lab/lab.sh
LAB=~/os-project/lab
note() { echo "$1  PID $2" | tee -a $LAB/pids.txt; }
rm -f $LAB/pids.txt /tmp/lpmfifo /tmp/lpm.lock

nice -n 19 yes > /dev/null &                         note "cpu-hog      " $!
sleep 100000 &                                       note "sleeper      " $!
bash -c 'sleep 100100 & sleep 100200 & wait' &       note "parent+2kids " $!
python3 -c 'import os,time
if os.fork() == 0: os._exit(0)
time.sleep(100000)' &                                note "zombie-parent" $!
sleep 100300 & sleep 0.2; kill -STOP $!;             note "stopped      " $!
python3 -c 'import time; x = b"x" * (300*1024*1024); time.sleep(100000)' &  note "mem-300MB    " $!
mkfifo /tmp/lpmfifo; cat /tmp/lpmfifo > /dev/null &  note "fifo-waiter  " $!
flock /tmp/lpm.lock sleep 100000 &                   note "lock-holder  " $!
sleep 0.5; flock /tmp/lpm.lock echo got-lock &       note "lock-waiter  " $!
for i in 1 2 3; do sleep 200000 & done;              note "3x sleep     " "(for pkill tests)"
python3 -m http.server 8080 > /dev/null 2>&1 &       note "web-8080     " $!

lab_cleanup() {
  kill -CONT $(jobs -p) 2>/dev/null; kill $(jobs -p) 2>/dev/null
  pkill -u "$USER" -x sleep; rm -f /tmp/lpmfifo /tmp/lpm.lock
  echo "Lab ready." > /dev/null; echo "Lab cleaned."
}
echo "Lab ready. PIDs saved in $LAB/pids.txt. Clean up with: lab_cleanup"
