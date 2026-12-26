#!/usr/bin/env python3
"""The networks of link-lab.sh, one unprivileged namespace per case.

Each case builds a small internet (the relays and the lookup iroh uses, under their real
names), a home router with a computer and a phone behind it, and a mobile network, all from
network namespaces inside a user namespace: nothing of this computer's own network is touched
and no packet leaves it. Two real links then run over it, and the case measures them.
"""

import argparse
import json
import os
import queue
import random
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor

RELAYS = {"use1-1": 21, "usw1-1": 22, "euc1-1": 23, "aps1-1": 24}
PATIENCE = 60
CASES = {}


def case(about):
    def keep(function):
        CASES[function.__name__.replace("_", "-")] = (about, function)
        return function

    return keep


def sh(command, check=True):
    return subprocess.run(command, shell=True, check=check, capture_output=True, text=True)


class Device:
    """One running link, driven through its commands and read through its events."""

    def __init__(self, lab, name, kind, clock=None, shim=False):
        self.lab, self.name, self.kind, self.clock, self.shim = lab, name, kind, clock, shim or clock is not None
        self.binary, self.events, self.seen, self.process = lab.binary, queue.Queue(), [], None
        self.start()

    def start(self):
        env = dict(os.environ, ORITHER_LAB_ROOT=f"{self.lab.dir}/root.der", RUST_LOG=os.environ.get("LAB_LOG", "off"))
        if self.shim:
            env.update(LD_PRELOAD=self.lab.system_shim(), LAB_PORTS_STUCK=f"{self.lab.dir}/ports-stuck", LAB_DEAF=f"{self.lab.dir}/deaf", LAB_CLOCK_SHIFT=str(self.clock or 0))
        log = open(f"{self.lab.dir}/{self.name}.log", "a")
        self.process = subprocess.Popen(
            ["nsenter", f"--net=/run/netns/{self.name}", self.binary, "device", f"{self.lab.dir}/{self.name}", self.name, self.kind],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log, text=True, bufsize=1, env=env)
        threading.Thread(target=self.read, args=(self.process,), daemon=True).start()
        self.id = self.wait("started", 30)["id"]

    def read(self, process):
        for line in process.stdout:
            event = json.loads(line)
            event["at"] = time.monotonic()
            self.seen.append(event)
            self.events.put(event)

    def tell(self, command):
        self.process.stdin.write(command + "\n")

    def wait(self, wanted, patience=PATIENCE):
        """The next event named in `wanted`, or None once patience runs out."""
        wanted, until = wanted.split("|"), time.monotonic() + patience
        while (left := until - time.monotonic()) > 0:
            try:
                event = self.events.get(timeout=left)
            except queue.Empty:
                return None
            if event["event"] in wanted:
                return event
        return None

    def forget_events(self):
        while not self.events.empty():
            self.events.get()

    def kill(self):
        """As the system ends an app: without a goodbye."""
        self.process.kill()
        self.process.wait()
        self.forget_events()

    def answers(self, patience=PATIENCE):
        """How long until a call gets an answer, in seconds, with its route."""
        began = time.monotonic()
        while time.monotonic() - began < patience:
            self.forget_events()
            self.tell("ping")
            event = self.wait("pong|silence|offline", 6)
            if event and event["event"] == "pong":
                return time.monotonic() - began, event["route"]
            time.sleep(0.1)
        return None, None


class Lab:
    def __init__(self, binary):
        self.binary = binary
        # An older version of the devices can meet the relays of a newer one.
        self.internet = os.environ.get("LAB_INTERNET", binary)
        self.dir = tempfile.mkdtemp(prefix="link-lab-", dir=os.environ.get("LAB_DIR"))
        self.servers = []
        sh("mount -t tmpfs tmpfs /run && mkdir -p /run/netns && ip link set lo up")
        self.backbone()
        self.home()

    def namespace(self, name):
        sh(f"ip netns add {name} && ip -n {name} link set lo up")
        self.inside(name, "sysctl -qw net.ipv4.ip_forward=1 net.ipv6.conf.all.forwarding=1 net.ipv6.conf.all.accept_dad=0 net.ipv6.conf.default.accept_dad=0")

    def inside(self, name, command, check=True):
        return subprocess.run(["nsenter", f"--net=/run/netns/{name}", "sh", "-c", command], check=check, capture_output=True, text=True)

    def nft(self, name, rules):
        subprocess.run(["nsenter", f"--net=/run/netns/{name}", "nft", "-f", "-"], input=rules, check=True, text=True)

    def nft_here(self, rules):
        subprocess.run(["nft", "-f", "-"], input=rules, check=True, text=True)

    def plug(self, switch, name, port="eth0", delay=0):
        """A cable from a switch in the lab's own namespace to `name`."""
        sh(f"ip link add {switch}-{name} type veth peer name {port} netns {name}")
        sh(f"ip link set {switch}-{name} master {switch} up && ip -n {name} link set {port} up")
        if delay:
            sh(f"tc qdisc add dev {switch}-{name} root netem delay {delay}ms")
            self.inside(name, f"tc qdisc add dev {port} root netem delay {delay}ms")

    def backbone(self):
        sh("ip link add wan type bridge && ip link set wan up")
        sh(f"{self.internet} root {self.dir}")
        with open(f"{self.dir}/hosts", "w") as hosts:
            for name, host in RELAYS.items():
                hosts.write(f"{name}.relay.n0.iroh.link 203.0.113.{host}\n{name}.relay.n0.iroh.link 2001:db8::{host}\n")
            hosts.write("dns.iroh.link 203.0.113.53\ndns.iroh.link 2001:db8::53\n")
        for index, (name, host) in enumerate(RELAYS.items()):
            self.server(name, host, "relay", delay=5 + index * 20)
        self.server("names", 53, "names", delay=5)
        with open(f"{self.dir}/resolv.conf", "w") as conf:
            conf.write("nameserver 203.0.113.53\n")
        sh(f"mount --bind {self.dir}/resolv.conf $(readlink -f /etc/resolv.conf)")

    def server(self, name, host, role, delay):
        self.namespace(name)
        self.plug("wan", name, delay=delay)
        self.inside(name, f"ip addr add 203.0.113.{host}/24 dev eth0; ip addr add 2001:db8::{host}/64 dev eth0 nodad")
        process = subprocess.Popen(
            ["nsenter", f"--net=/run/netns/{name}", self.internet, role, self.dir],
            stdout=subprocess.PIPE, stderr=open(f"{self.dir}/{name}.log", "w"), text=True)
        assert "up" in process.stdout.readline(), f"{name} did not start"
        self.servers.append(process)

    def router(self, name, host, lan, delay):
        """A router as at home: many devices behind one address, nothing let in unasked."""
        self.namespace(name)
        self.plug("wan", name, delay=delay)
        sh(f"ip link add {lan} type bridge mcast_snooping 0 && ip link set {lan} up")
        self.plug(lan, name, port="lan0")
        self.inside(name, f"ip addr add 203.0.113.{host}/24 dev eth0; ip addr add 2001:db8::{host}/64 dev eth0 nodad")
        self.nft(name, """
            table inet router {
                chain in { type filter hook input priority 0; iif eth0 ct state new drop; }
                chain through { type filter hook forward priority 0; iif eth0 ct state new drop; }
                chain blocked { type filter hook forward priority -1; }
            }
            table ip nat {
                chain out { type nat hook postrouting priority 100; oif eth0 masquerade; }
            }
        """)

    def home(self):
        self.router("home", 101, "lan", delay=5)
        self.inside("home", "ip addr add 192.168.1.1/24 dev lan0; ip addr add 2001:db8:1::1/64 dev lan0 nodad")
        sh("ip -n names route add 2001:db8:1::/64 via 2001:db8::101")
        for relay in RELAYS:
            sh(f"ip -n {relay} route add 2001:db8:1::/64 via 2001:db8::101")
        self.router("mobile", 102, "cell", delay=20)
        self.inside("mobile", "ip addr add 10.64.0.1/16 dev lan0")
        self.namespace("pc")
        self.plug("lan", "pc")
        self.inside("pc", "ip addr add 192.168.1.10/24 dev eth0; ip route add default via 192.168.1.1")
        self.namespace("phone")
        self.plug("lan", "phone", port="wlan0", delay=2)
        self.plug("cell", "phone", port="rmnet0", delay=5)
        self.inside("phone", "ip link set rmnet0 down")
        self.wifi()

    def wifi(self, host=20):
        self.inside("phone", f"ip link set rmnet0 down; ip link set wlan0 up; ip -4 addr flush dev wlan0; ip addr add 192.168.1.{host}/24 dev wlan0; ip route replace default via 192.168.1.1")

    def cellular(self):
        self.inside("phone", "ip link set wlan0 down; ip link set rmnet0 up; ip addr replace 10.64.0.20/16 dev rmnet0; ip route replace default via 10.64.0.1")

    def block(self, router, rule):
        self.inside(router, f"nft add rule inet router blocked {rule}")

    def no_internet(self):
        """The router is up and its line is dead, as at a cabin or after an outage."""
        self.block("home", "oif eth0 drop")

    def internet_back(self):
        self.inside("home", "nft flush chain inet router blocked")

    def no_multicast(self):
        self.nft_here("""
            table bridge air {
                chain pass {
                    type filter hook forward priority 0;
                    ip daddr 224.0.0.0/4 drop
                    ip6 daddr ff00::/8 udp dport 5353 drop
                }
            }
        """)

    def isolate(self):
        """Wi-Fi clients reach the router and never each other, as at hotels and the owner's home."""
        sh("bridge link set dev lan-pc isolated on && bridge link set dev lan-phone isolated on")

    def slow(self, servers, delay):
        for name in servers:
            sh(f"tc qdisc change dev wan-{name} root netem delay {delay}ms")
            self.inside(name, f"tc qdisc change dev eth0 root netem delay {delay}ms")

    def firewall_pc(self):
        """Windows' firewall after Cancel: only answers come in."""
        self.nft("pc", """
            table inet windows {
                chain in {
                    type filter hook input priority 0; policy drop;
                    iif lo accept
                    ct state established,related accept
                    meta l4proto ipv6-icmp accept
                }
            }
        """)

    def system_shim(self):
        """Gives a device another clock, ports that cannot be taken again once left, and
        sockets that go deaf, all of them, until an endpoint takes a port anew."""
        library = f"{self.dir}/shim.so"
        if not os.path.exists(library):
            source = """
                #define _GNU_SOURCE
                #include <dlfcn.h>
                #include <errno.h>
                #include <netinet/in.h>
                #include <stdlib.h>
                #include <sys/socket.h>
                #include <time.h>
                #include <unistd.h>
                int clock_gettime(clockid_t id, struct timespec *now) {
                    static int (*real)(clockid_t, struct timespec *);
                    if (!real) real = dlsym(RTLD_NEXT, "clock_gettime");
                    int result = real(id, now);
                    if (id == CLOCK_REALTIME) now->tv_sec += atol(getenv("LAB_CLOCK_SHIFT"));
                    return result;
                }
                static int is(const char *name) { return !access(getenv(name), F_OK); }
                static int cured;
                static int deaf(int fd) {
                    int domain = 0;
                    socklen_t size = sizeof domain;
                    if (cured || !is("LAB_DEAF")) return 0;
                    getsockopt(fd, SOL_SOCKET, SO_DOMAIN, &domain, &size);
                    return domain == AF_INET || domain == AF_INET6;
                }
                #define HEARING(type, name, args, pass) type name args { \\
                    type (*real) args = dlsym(RTLD_NEXT, #name); \\
                    type got = real pass; \\
                    if (got < 0 || !deaf(fd)) return got; \\
                    errno = EAGAIN; \\
                    return -1; \\
                }
                HEARING(ssize_t, recv, (int fd, void *to, size_t size, int flags), (fd, to, size, flags))
                HEARING(ssize_t, recvfrom, (int fd, void *to, size_t size, int flags, struct sockaddr *from, socklen_t *length), (fd, to, size, flags, from, length))
                HEARING(ssize_t, recvmsg, (int fd, struct msghdr *message, int flags), (fd, message, flags))
                HEARING(int, recvmmsg, (int fd, struct mmsghdr *messages, unsigned count, int flags, struct timespec *wait), (fd, messages, count, flags, wait))
                int bind(int fd, const struct sockaddr *address, socklen_t size) {
                    int (*real)(int, const struct sockaddr *, socklen_t) = dlsym(RTLD_NEXT, "bind");
                    /* The port is at the same place for IPv4 and IPv6. */
                    int internet = address->sa_family == AF_INET || address->sa_family == AF_INET6;
                    int port = internet ? ntohs(((struct sockaddr_in *)address)->sin_port) : 0;
                    if (port && is("LAB_PORTS_STUCK")) {
                        errno = EADDRINUSE;
                        return -1;
                    }
                    /* Not the port of local discovery, which others open as well. */
                    if (port && port != 5353 && is("LAB_DEAF")) cured = 1;
                    return real(fd, address, size);
                }
            """
            subprocess.run(["cc", "-shared", "-fPIC", "-w", "-x", "c", "-", "-o", library], input=source, text=True, check=True)
        return library

    def devices(self, settle=3, clock=None, shim=False, dials=None):
        """`dials` names the device that opens the sessions, which the smaller id does."""
        self.pc = Device(self, "pc", "desktop")
        self.phone = Device(self, "phone", "phone", clock, shim)
        while dials and dials != min((self.pc, self.phone), key=lambda device: device.id).name:
            self.phone.kill()
            shutil.rmtree(f"{self.dir}/phone")
            self.phone.start()
        time.sleep(settle)

    def plug_cable(self):
        """A cable leads past every network, as adb's does."""
        self.pc.tell(f"cable {self.dir}/cable")
        assert self.pc.wait("waiting", 10), "the computer takes no cable"
        self.phone.tell(f"cable {self.dir}/cable")
        assert self.pc.wait("cable", 10) and self.phone.wait("cable", 10), "no cable"

    def unplug(self):
        self.pc.tell("unplug")
        self.phone.tell("unplug")

    def link(self):
        """Links the two over a cable as setup does, and leaves it plugged in."""
        self.pc.tell("linking")
        self.plug_cable()
        self.pc.tell(f"key {self.phone.id}")
        self.phone.tell(f"join {self.pc.wait('key', 10)['key']}")
        joined = self.phone.wait("joined|refused", 40)
        assert joined and joined["event"] == "joined", f"could not link first: {joined}"
        assert self.phone.answers(10)[1] == "cable", "linked, and then no session over the cable"

    def reconnect(self, what, patience=PATIENCE, by=None):
        took, route = (by or self.pc).answers(patience)
        return {"reconnect": what, "ok": took is not None, "seconds": took and round(took, 2), "route": route}


def unplugged(lab):
    """Links over a cable and pulls it out: how long until the two talk over the network."""
    lab.link()
    time.sleep(3)
    lab.unplug()
    return [lab.reconnect("linked and unplugged", by=lab.phone)]


@case("One Wi-Fi, internet works")
def same_wifi(lab):
    lab.devices()
    return unplugged(lab)


@case("One Wi-Fi, no internet")
def no_internet(lab):
    lab.no_internet()
    lab.devices()
    return unplugged(lab)


@case("One Wi-Fi, no internet, router drops multicast")
def no_internet_no_multicast(lab):
    lab.no_internet()
    lab.no_multicast()
    lab.devices()
    return unplugged(lab)


@case("Router keeps Wi-Fi devices apart, internet works")
def isolated(lab):
    lab.isolate()
    lab.devices()
    return unplugged(lab)


@case("Router keeps Wi-Fi devices apart, no internet (cannot work)")
def isolated_no_internet(lab):
    lab.isolate()
    lab.no_internet()
    lab.devices()
    return unplugged(lab)


@case("Phone on mobile data")
def mobile_data(lab):
    lab.cellular()
    lab.devices()
    return unplugged(lab)


@case("Phone on mobile data, computer's network blocks UDP")
def mobile_udp_blocked(lab):
    lab.cellular()
    lab.block("home", "meta l4proto udp udp dport != 53 udp sport != 53 drop")
    lab.devices()
    return unplugged(lab)


@case("Phone on mobile data, lookup service down")
def mobile_lookup_down(lab):
    lab.cellular()
    lab.inside("names", "nft add table inet f; nft 'add chain inet f in { type filter hook input priority 0; }'; nft add rule inet f in tcp dport 443 drop")
    lab.devices()
    return unplugged(lab)


@case("Phone on mobile data, lookup service rate-limits")
def mobile_lookup_limited(lab):
    lab.cellular()
    open(f"{lab.dir}/lookup-refuses", "w").close()
    lab.devices()
    return unplugged(lab)


@case("Phone on mobile data, internet slow (relays and lookup 600 ms away)")
def mobile_slow(lab):
    lab.cellular()
    lab.slow([*RELAYS, "names"], 300)
    lab.devices(settle=6)
    return unplugged(lab)


@case("One Wi-Fi, relays blocked, internet otherwise works")
def relays_blocked(lab):
    lab.block("home", "ip daddr 203.0.113.21-203.0.113.24 drop")
    lab.devices()
    return unplugged(lab)


@case("Phone on mobile data, relays blocked at the computer (cannot work)")
def mobile_relays_blocked(lab):
    lab.cellular()
    lab.block("home", "ip daddr 203.0.113.21-203.0.113.24 drop")
    lab.devices()
    return unplugged(lab)


@case("Computer's traffic goes through a VPN, no internet beyond it")
def vpn(lab):
    lab.namespace("vpn")
    sh("ip link add vpn0 netns pc type veth peer name eth0 netns vpn")
    lab.inside("vpn", "ip addr add 10.8.0.1/24 dev eth0; ip link set eth0 up")
    lab.inside("pc", "ip addr add 10.8.0.2/24 dev vpn0; ip link set vpn0 up; ip route replace default via 10.8.0.1")
    lab.devices()
    return unplugged(lab)


@case("IPv6 only")
def ipv6_only(lab):
    with open(f"{lab.dir}/resolv.conf", "w") as conf:
        conf.write("nameserver 2001:db8::53\n")
    lab.inside("pc", "ip -4 addr flush dev eth0; ip addr add 2001:db8:1::10/64 dev eth0 nodad; ip -6 route add default via 2001:db8:1::1")
    lab.inside("phone", "ip -4 addr flush dev wlan0; ip addr add 2001:db8:1::20/64 dev wlan0 nodad; ip -6 route add default via 2001:db8:1::1")
    lab.devices()
    return unplugged(lab)


def crowd(lab):
    for index in range(9):
        lab.inside("pc", f"ip link add docker{index} type bridge; ip addr add 172.{17 + index}.0.1/16 dev docker{index}; ip link set docker{index} up")
    lab.inside("pc", "ip link add tail0 type bridge; ip addr add 100.72.1.1/32 dev tail0; ip link set tail0 up")


@case("Computer with docker, tailscale and virtual switches, no internet")
def many_interfaces(lab):
    crowd(lab)
    lab.no_internet()
    lab.devices()
    return unplugged(lab)


@case("Computer's multicast goes to a virtual switch, no internet")
def virtual_switch_first(lab):
    crowd(lab)
    lab.inside("pc", "ip route add 224.0.0.0/4 dev docker3")
    lab.no_internet()
    lab.devices()
    return unplugged(lab)


@case("Firewall blocks the computer (Cancel on Windows), internet works")
def firewalled(lab):
    lab.firewall_pc()
    lab.devices()
    return unplugged(lab)


@case("Firewall blocks the computer (Cancel on Windows), no internet")
def firewalled_no_internet(lab):
    lab.firewall_pc()
    lab.no_internet()
    lab.devices()
    return unplugged(lab)


@case("Phone's clock is a year behind, one Wi-Fi")
def wrong_clock(lab):
    lab.devices(clock=-365 * 86400)
    return unplugged(lab)


@case("Phone's clock is a year behind, on mobile data: no server's certificate is valid yet (cannot work)")
def wrong_clock_mobile(lab):
    lab.cellular()
    lab.devices(clock=-365 * 86400)
    return unplugged(lab)


@case("Computer started before its network came up, no internet")
def network_after_start(lab):
    lab.no_internet()
    lab.inside("pc", "ip link set eth0 down")
    lab.devices()
    lab.inside("pc", "ip link set eth0 up; ip route add default via 192.168.1.1")
    time.sleep(4)
    return unplugged(lab)


@case("A key without its cable links nobody, over no network (has to fail)")
def key_without_cable(lab):
    lab.devices()
    lab.pc.tell("linking")
    lab.plug_cable()
    lab.pc.tell(f"key {lab.phone.id}")
    key = lab.pc.wait("key", 10)["key"]
    lab.unplug()
    time.sleep(1)
    lab.phone.tell(f"join {key}")
    joined = lab.phone.wait("joined|refused", 60)
    return [{"reconnect": "the key", "ok": joined["event"] == "joined", "seconds": None, "why": joined.get("why"), "route": None}]


def linked(lab):
    lab.link()
    lab.unplug()
    took, _ = lab.phone.answers()
    assert took is not None, "no session once the cable was out"
    for device in (lab.pc, lab.phone):
        if newer := os.environ.get(f"LAB_UPDATE_{device.name.upper()}"):
            device.kill()
            device.binary = newer
            device.start()
            assert device.answers(PATIENCE)[0] is not None, f"no session once the {device.name} was updated"
    time.sleep(3)


def restarts(lab):
    results = []
    for device, other, what in ((lab.pc, lab.phone, "computer's app"), (lab.phone, lab.pc, "phone's app")):
        device.kill()
        time.sleep(2)
        device.start()
        results.append(lab.reconnect(f"{what} restarted", by=device))
        time.sleep(3)
    return results


@case("Linked, one Wi-Fi: apps restart")
def restart(lab):
    lab.devices()
    linked(lab)
    return restarts(lab)


@case("Linked, no internet: apps restart")
def restart_no_internet(lab):
    lab.devices()
    linked(lab)
    lab.no_internet()
    return restarts(lab)


@case("Linked, no internet, no multicast: apps restart")
def restart_no_internet_no_multicast(lab):
    lab.devices()
    linked(lab)
    lab.no_internet()
    lab.no_multicast()
    return restarts(lab)


@case("Linked, phone on mobile data: apps restart")
def restart_mobile(lab):
    lab.devices()
    linked(lab)
    lab.cellular()
    time.sleep(12)
    return restarts(lab)


@case("Linked, lookup service down, phone on mobile data: apps restart")
def restart_mobile_lookup_down(lab):
    lab.devices()
    linked(lab)
    lab.cellular()
    time.sleep(12)
    lab.inside("names", "nft add table inet f; nft 'add chain inet f in { type filter hook input priority 0; }'; nft add rule inet f in tcp dport 443 drop; nft add rule inet f in udp dport 53 drop")
    return restarts(lab)


@case("Linked: phone goes from Wi-Fi to mobile data and back")
def wifi_to_mobile(lab):
    lab.devices()
    linked(lab)
    lab.cellular()
    if os.environ.get("LAB_TELL_NETWORK", "1") == "1":
        lab.phone.tell("network")
    results = [lab.reconnect("Wi-Fi to mobile data")]
    time.sleep(8)
    lab.wifi()
    if os.environ.get("LAB_TELL_NETWORK", "1") == "1":
        lab.phone.tell("network")
    return results + [lab.reconnect("mobile data to Wi-Fi")]


def comes_back(lab, seconds, what, back, shim=False):
    """The phone loses every network for a while. Its app is told as Android tells it."""
    lab.devices(shim=shim)
    linked(lab)
    # How long a lost session lives on depends on when in the 5 seconds between two signs
    # of life the network goes. At a fixed moment every run would be the same one.
    time.sleep(random.uniform(0, 5))
    lab.inside("phone", "ip link set wlan0 down")
    lab.phone.tell("network")
    if shim:
        open(f"{lab.dir}/ports-stuck", "w").close()
    time.sleep(seconds)
    back()
    lab.phone.tell("network")
    return [lab.reconnect(f"{what} after {seconds} s", patience=90, by=lab.phone)]


@case("Linked: the phone's network is gone for 5 s")
def gone_short(lab):
    return comes_back(lab, 5, "the same Wi-Fi", lab.wifi)


@case("Linked: the phone's network is gone for 30 s")
def gone(lab):
    return comes_back(lab, 30, "the same Wi-Fi", lab.wifi)


@case("Linked: the phone's network is gone for 120 s")
def gone_long(lab):
    return comes_back(lab, 120, "the same Wi-Fi", lab.wifi)


@case("Linked: the phone's network comes back with another address")
def gone_new_address(lab):
    return comes_back(lab, 30, "another address", lambda: lab.wifi(host=77))


@case("Linked: the phone leaves the Wi-Fi and finds mobile data")
def gone_to_mobile(lab):
    return comes_back(lab, 30, "mobile data", lab.cellular)


@case("Linked: the phone's network comes back and its port does not, as on Android's emulator")
def port_stuck(lab):
    return comes_back(lab, 30, "Wi-Fi without the port", lab.wifi, shim=True)


@case("Linked: the same on mobile data")
def port_stuck_mobile(lab):
    return comes_back(lab, 30, "mobile data without the port", lab.cellular, shim=True)


@case("Linked: the phone's endpoint goes deaf, for whatever reason")
def deaf(lab):
    lab.devices(shim=True)
    linked(lab)
    open(f"{lab.dir}/deaf", "w").close()
    # What was on its way still arrives.
    time.sleep(1)
    return [lab.reconnect("deaf for 1 s", patience=180, by=lab.phone)]


@case("Linked: a file goes over a slow link while Android reports one network after the other")
def busy(lab):
    lab.devices()
    linked(lab)
    # A second of data takes a second, and up to 6 of them wait in the router.
    lab.inside("phone", "tc qdisc replace dev wlan0 root netem rate 2mbit limit 1000")
    lab.phone.tell("send")
    assert lab.phone.wait("sending", 10), "no stream"
    began = time.monotonic()
    cut = None
    while not cut and time.monotonic() - began < 40:
        lab.phone.tell("network")
        cut = lab.phone.wait("cut", 5)
    return [{"reconnect": "the file went on for", "ok": not cut, "seconds": round((cut["at"] if cut else time.monotonic()) - began, 2),
             "why": cut and "it was cut", "route": "local"}]


def alone(lab, during=lambda minute: None):
    """What a phone spends on a computer that is off. Give it time with LAB_MINUTES."""
    linked(lab)
    lab.pc.kill()

    def packets():
        # Not from /sys, which shows the real computer's devices here.
        counted = json.loads(lab.inside("phone", "ip -s -j link show wlan0").stdout)[0]["stats64"]
        return counted["rx"]["packets"] + counted["tx"]["packets"]

    spent, last = [], packets()
    for minute in range(int(os.environ.get("LAB_MINUTES", 4))):
        during(minute)
        time.sleep(60)
        now = packets()
        spent.append(now - last)
        last = now
    renewed = open(f"{lab.dir}/phone.log").read().count("making it anew")
    lab.pc.start()
    each = " ".join(map(str, spent))
    return [lab.reconnect(f"the computer is back, after {renewed} new endpoints and {each} packets, minute by minute", patience=90)]


@case("Linked: the computer is off, for a phone alone at home")
def computer_off(lab):
    lab.devices()
    return alone(lab)


@case("Linked: the computer is off, and the phone's place on the internet keeps changing")
def computer_off_restless(lab):
    """The router gives the phone another port after every pause, as mobile networks do, and
    the relay it uses gets slow after two minutes, so that iroh takes another."""
    lab.devices()
    lab.inside("home", "sysctl -qw net.netfilter.nf_conntrack_udp_timeout=3 net.netfilter.nf_conntrack_udp_timeout_stream=3")
    lab.inside("home", "nft flush chain ip nat out && nft add rule ip nat out oif eth0 masquerade random")
    return alone(lab, lambda minute: lab.slow(["use1-1"], 200) if minute == 2 else None)


def back(lab, dials, mobile):
    """The computer is off for LAB_MINUTES. Its app starts, and the time until the two talk
    counts from there."""
    lab.devices(dials=dials)
    linked(lab)
    lab.pc.kill()
    time.sleep(20)
    if mobile:
        lab.cellular()
        lab.phone.tell("network")
    # Not at the same moment of the phone's pauses each time.
    time.sleep(float(os.environ.get("LAB_MINUTES", 4)) * 60 + random.uniform(0, 60))
    began = time.monotonic()
    lab.pc.start()
    result = lab.reconnect("the computer is back", patience=400, by=lab.phone)
    return [result | {"seconds": result["ok"] and round(time.monotonic() - began, 2)}]


@case("Linked: the computer was off for minutes, and the phone is the one that dials")
def back_phone_dials(lab):
    return back(lab, "phone", mobile=False)


@case("Linked: the computer was off for minutes, and the phone can only ring")
def back_phone_rings(lab):
    return back(lab, "pc", mobile=False)


@case("Linked: the same, and the phone, which dials, went over to mobile data meanwhile")
def back_mobile_phone_dials(lab):
    return back(lab, "phone", mobile=True)


@case("Linked: the same, and the phone, which can only ring, went over to mobile data meanwhile")
def back_mobile_phone_rings(lab):
    return back(lab, "pc", mobile=True)


@case("Linked: both lose the network for 100 s")
def outage(lab):
    lab.devices()
    linked(lab)
    lab.isolate()
    lab.no_internet()
    time.sleep(100)
    sh("bridge link set dev lan-pc isolated off && bridge link set dev lan-phone isolated off")
    lab.internet_back()
    return [lab.reconnect("after an outage of 100 s", patience=90)]


@case("Linked: the phone is off for 100 s, then its Wi-Fi comes back")
def phone_away(lab):
    lab.devices()
    linked(lab)
    lab.inside("phone", "ip link set wlan0 down")
    time.sleep(100)
    lab.wifi()
    lab.phone.tell("network")
    return [lab.reconnect("phone back in range", patience=90)]


@case("Linked: the computer sleeps for 100 s")
def computer_sleeps(lab):
    lab.devices()
    linked(lab)
    subprocess.run(["kill", "-STOP", str(lab.pc.process.pid)], check=True)
    time.sleep(100)
    subprocess.run(["kill", "-CONT", str(lab.pc.process.pid)], check=True)
    return [lab.reconnect("computer woke", patience=90, by=lab.phone)]


@case("What each side finds out about the connection, one trouble after the other")
def diagnosis(lab):
    lab.devices()
    linked(lab)
    results = []

    def finds(device, other, trouble, wanted):
        device.forget_events()
        device.tell(f"diagnose {other.id}")
        found = device.wait("diagnosis", 5)
        reason = found and found["reason"]
        results.append({"reconnect": f"{trouble}, {device.name}", "ok": reason == wanted, "seconds": 0, "route": reason, "why": f"{reason} instead of {wanted}"})

    pc, phone = lab.pc, lab.phone
    finds(pc, phone, "one Wi-Fi", "fine")
    lab.isolate()
    time.sleep(45)
    assert pc.answers()[1] == "relay", "not over a relay"
    finds(pc, phone, "a router that keeps them apart", "kept_apart")
    finds(phone, pc, "a router that keeps them apart", "kept_apart")
    phone.kill()
    finds(pc, phone, "the phone's app is closed", "no_answer")
    phone.start()
    assert phone.answers()[0] is not None, "the phone is not back"
    lab.block("home", "ip daddr 203.0.113.21-203.0.113.24 drop")
    time.sleep(35)
    finds(pc, phone, "relays blocked", "no_servers")
    lab.no_internet()
    # A router that asks others for names, and gets no answer either.
    finds(pc, phone, "the router's line is dead", "no_internet")
    lab.inside("pc", "ip link set eth0 down")
    pc.tell("network")
    finds(pc, phone, "the cable is out", "no_network")
    return results


def run_inside(name, binary):
    lab = Lab(binary)
    try:
        results = CASES[name][1](lab)
    except Exception as error:  # A case that cannot even start says so, and the rest go on.
        results = [{"ok": False, "why": f"{type(error).__name__}: {error} {getattr(error, 'stderr', '') or ''}".strip()}]
    if os.environ.get("LAB_DEBUG"):
        for device in (getattr(lab, "pc", None), getattr(lab, "phone", None)):
            for event in device.seen if device else []:
                print(device.name, json.dumps(event), file=sys.stderr)
    print(json.dumps(results))
    if not os.environ.get("LAB_KEEP"):
        shutil.rmtree(lab.dir, ignore_errors=True)


def run_outside(name, binary):
    command = ["unshare", "-Urnm", "--pid", "--fork", "--kill-child", "--mount-proc", sys.executable, os.path.abspath(__file__), "--inside", name, "--binary", binary]
    done = subprocess.run(command, capture_output=True, text=True)
    if os.environ.get("LAB_DEBUG"):
        sys.stderr.write(done.stderr)
    try:
        return json.loads(done.stdout.splitlines()[-1])
    except (IndexError, ValueError):
        return [{"ok": False, "why": done.stderr[-600:]}]


def summary(results):
    """Every time of a case that ran more than once, the quickest first."""
    for what in dict.fromkeys(one.get("reconnect", "") for one in results):
        same = [one for one in results if one.get("reconnect", "") == what]
        times = sorted(one["seconds"] for one in same if one["ok"])
        failed = [one.get("why") or "never" for one in same if not one["ok"]]
        print(f"  {what}: {' '.join(f'{time:g}' for time in times)} s" + (f", FAILED {len(failed)}: {failed[0]}" if failed else ""))


def main():
    arguments = argparse.ArgumentParser(description=__doc__)
    arguments.add_argument("cases", nargs="*", help="which cases to run, all by default")
    arguments.add_argument("--binary", required=True)
    arguments.add_argument("--inside", help=argparse.SUPPRESS)
    arguments.add_argument("--jobs", type=int, default=6)
    arguments.add_argument("--repeat", type=int, default=1, help="run every case so often and show all times")
    arguments.add_argument("--json", help="also write the results here")
    for name, what in (("pc", "computer"), ("phone", "phone")):
        arguments.add_argument(f"--update-{name}", help=f"the {what} runs this binary once the two are linked")
    options = arguments.parse_args()
    if options.inside:
        return run_inside(options.inside, options.binary)
    chosen = options.cases or list(CASES)
    unknown = [name for name in chosen if name not in CASES]
    if unknown:
        sys.exit(f"unknown: {', '.join(unknown)}\n" + "\n".join(f"  {name}: {about}" for name, (about, _) in CASES.items()))
    for name in ("pc", "phone"):
        if newer := getattr(options, f"update_{name}"):
            os.environ[f"LAB_UPDATE_{name.upper()}"] = os.path.abspath(newer)
    results = {}
    runs = [name for name in chosen for _ in range(options.repeat)]
    with ThreadPoolExecutor(options.jobs) as pool:
        for name, result in zip(runs, pool.map(lambda name: run_outside(name, options.binary), runs)):
            several = results.setdefault(name, [])
            several.extend(result)
            if options.repeat > 1:
                if len(several) == options.repeat * len(result):
                    print(f"{CASES[name][0]} ({name})")
                    summary(several)
                    sys.stdout.flush()
                continue
            print(f"{CASES[name][0]} ({name})")
            for one in result:
                what = one.get("reconnect", "")
                if one["ok"]:
                    print(f"  ok    {what}: {one['seconds']} s, {one['route']}")
                else:
                    print(f"  FAIL  {what}: after {one.get('seconds')} s, {one.get('why')}")
            sys.stdout.flush()
    if options.json:
        with open(options.json, "w") as out:
            json.dump(results, out, indent=1)


main()
