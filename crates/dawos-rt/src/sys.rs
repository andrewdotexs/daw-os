//! The calls to the C library, and through it to the kernel.
//!
//! The only module of the workspace with `unsafe` code. Each function
//! wraps one call, checks its result and hands out plain Rust types.
//! Some make no call. Two read and write the registers of a thread in
//! the state the kernel hands a signal handler (see `dispatch`); one
//! calls the filter cascade in the form compiled for AVX2 and FMA, once
//! the processor has said it has both (see `dsp`); one reads and writes
//! the control register of the vector unit. Those of the sockets of the
//! control plane make the two or three calls it takes to have a socket
//! that listens or is connected, each checked.

use std::io;
use std::sync::atomic::AtomicU32;

/// Nanoseconds of the monotonic clock: the clock that never jumps and
/// that the kernel uses for timers. On x86-64 this does not enter the
/// kernel (it goes through the vDSO), so it is allowed in the compute
/// phase of the cycle (ADR 0021).
pub(crate) fn monotonic_ns() -> u64 {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `now` is a valid, writable timespec, and CLOCK_MONOTONIC
    // exists on every Linux this code runs on; the call cannot fail with
    // these arguments.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now) };
    // The monotonic clock starts at boot: both fields are non-negative.
    (now.tv_sec as u64) * 1_000_000_000 + now.tv_nsec as u64
}

/// Sleep until the monotonic clock reaches `deadline_ns`. Returns at
/// once if that instant has already passed. This is a blocking system
/// call: it belongs to the wait phase of the cycle.
pub(crate) fn sleep_until_ns(deadline_ns: u64) {
    let deadline = libc::timespec {
        tv_sec: (deadline_ns / 1_000_000_000) as libc::time_t,
        tv_nsec: (deadline_ns % 1_000_000_000) as libc::c_long,
    };
    loop {
        // SAFETY: `deadline` is a valid timespec that outlives the call;
        // with TIMER_ABSTIME the last argument is not written and may be
        // null.
        let result = unsafe {
            libc::clock_nanosleep(
                libc::CLOCK_MONOTONIC,
                libc::TIMER_ABSTIME,
                &deadline,
                std::ptr::null_mut(),
            )
        };
        // A signal interrupts the sleep: the deadline is absolute, so
        // sleeping again loses nothing.
        if result != libc::EINTR {
            return;
        }
    }
}

/// Take the whole-file lock of the kernel on an open file, for this
/// open file alone, without waiting. `Ok(false)` when another open
/// file holds it. The kernel lets go of it when the file is closed,
/// and so when the process dies, however it dies.
pub(crate) fn lock_exclusive(fd: i32) -> io::Result<bool> {
    // SAFETY: flock only reads its two whole-number arguments; a
    // descriptor that is not open gives an error, checked below.
    let result = unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) };
    if result == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    if error.kind() == io::ErrorKind::WouldBlock {
        Ok(false)
    } else {
        Err(error)
    }
}

/// The address of a socket of the Unix family at `path`.
fn unix_address(path: &std::path::Path) -> io::Result<(libc::sockaddr_un, libc::socklen_t)> {
    use std::os::unix::ffi::OsStrExt;
    let bytes = path.as_os_str().as_bytes();
    // SAFETY: an all-zero sockaddr_un is a valid one: no family, an
    // empty path.
    let mut address: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    // One byte is kept for the zero that ends the path.
    if bytes.is_empty() || bytes.len() >= address.sun_path.len() || bytes.contains(&0) {
        return Err(io::Error::from_raw_os_error(libc::ENAMETOOLONG));
    }
    address.sun_family = libc::AF_UNIX as libc::sa_family_t;
    for (to, from) in address.sun_path.iter_mut().zip(bytes) {
        *to = *from as libc::c_char;
    }
    Ok((
        address,
        std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t,
    ))
}

/// A new socket of the Unix family that carries whole packets in order
/// (`SOCK_SEQPACKET`), closed by the kernel if the process becomes
/// another program.
fn packet_socket() -> io::Result<std::os::fd::OwnedFd> {
    use std::os::fd::FromRawFd;
    // SAFETY: socket only reads its three whole-number arguments.
    let fd = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_SEQPACKET | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` was just given by the kernel, is open and belongs to
    // nobody else: the OwnedFd is its only owner and closes it once.
    Ok(unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) })
}

/// A packet socket that listens at `path`. Its accepts do not wait.
pub(crate) fn packet_listen(
    path: &std::path::Path,
    waiting: i32,
) -> io::Result<std::os::fd::OwnedFd> {
    use std::os::fd::AsRawFd;
    let socket = packet_socket()?;
    let (address, length) = unix_address(path)?;
    // SAFETY: `address` is a valid sockaddr_un of `length` bytes that
    // outlives the call, and bind only reads it.
    let bound = unsafe { libc::bind(socket.as_raw_fd(), (&raw const address).cast(), length) };
    if bound != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: listen only reads its two whole-number arguments.
    if unsafe { libc::listen(socket.as_raw_fd(), waiting) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fcntl with F_SETFL reads its whole-number arguments; the
    // descriptor is open.
    if unsafe { libc::fcntl(socket.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(socket)
}

/// A packet socket connected to the one that listens at `path`.
pub(crate) fn packet_connect(path: &std::path::Path) -> io::Result<std::os::fd::OwnedFd> {
    use std::os::fd::AsRawFd;
    let socket = packet_socket()?;
    let (address, length) = unix_address(path)?;
    // SAFETY: `address` is a valid sockaddr_un of `length` bytes that
    // outlives the call, and connect only reads it.
    let done = unsafe { libc::connect(socket.as_raw_fd(), (&raw const address).cast(), length) };
    if done != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(socket)
}

/// The next connection that waits at a listening socket, or `None` when
/// none does.
pub(crate) fn packet_accept(listener: i32) -> io::Result<Option<std::os::fd::OwnedFd>> {
    use std::os::fd::FromRawFd;
    // SAFETY: with two null pointers accept4 writes nothing: the
    // address of who connected is not asked for.
    let fd = unsafe {
        libc::accept4(
            listener,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            libc::SOCK_CLOEXEC,
        )
    };
    if fd >= 0 {
        // SAFETY: `fd` was just given by the kernel, is open and
        // belongs to nobody else.
        return Ok(Some(unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) }));
    }
    let error = io::Error::last_os_error();
    match error.kind() {
        // Who connected went away before being taken: not an error of
        // the listener.
        io::ErrorKind::WouldBlock
        | io::ErrorKind::Interrupted
        | io::ErrorKind::ConnectionAborted => Ok(None),
        _ => Err(error),
    }
}

/// Send `bytes` as one packet. A peer that went away is an error
/// (`BrokenPipe`), never a signal.
pub(crate) fn packet_send(socket: i32, bytes: &[u8], wait: bool) -> io::Result<()> {
    let flags = libc::MSG_NOSIGNAL | if wait { 0 } else { libc::MSG_DONTWAIT };
    loop {
        // SAFETY: `bytes` is a valid slice for the whole call, and send
        // only reads `bytes.len()` bytes of it.
        let sent = unsafe { libc::send(socket, bytes.as_ptr().cast(), bytes.len(), flags) };
        if sent >= 0 {
            // A packet socket takes a packet whole or not at all.
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// Receive one packet into `buffer`: its length, zero when the peer
/// closed. A packet longer than the buffer is an error (`InvalidData`)
/// and is lost. With `wait` false and nothing to read: `WouldBlock`.
pub(crate) fn packet_receive(socket: i32, buffer: &mut [u8], wait: bool) -> io::Result<usize> {
    // MSG_TRUNC: the length returned is that of the packet, also when
    // it did not fit.
    let flags = libc::MSG_TRUNC | if wait { 0 } else { libc::MSG_DONTWAIT };
    loop {
        // SAFETY: `buffer` is a valid, writable slice for the whole
        // call, and recv writes at most `buffer.len()` bytes into it.
        let got = unsafe { libc::recv(socket, buffer.as_mut_ptr().cast(), buffer.len(), flags) };
        if got >= 0 {
            let length = got as usize;
            return if length > buffer.len() {
                Err(io::Error::from(io::ErrorKind::InvalidData))
            } else {
                Ok(length)
            };
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// The user of the process at the other end of a connected socket, as
/// the kernel recorded it when the connection was made: the process
/// cannot say otherwise.
pub(crate) fn peer_user(socket: i32) -> io::Result<u32> {
    let mut peer = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `peer` is a valid, writable ucred and `length` says its
    // size; getsockopt writes at most that many bytes and the length
    // it wrote.
    let result = unsafe {
        libc::getsockopt(
            socket,
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut peer).cast(),
            &raw mut length,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error());
    }
    if length as usize != std::mem::size_of::<libc::ucred>() {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    Ok(peer.uid)
}

/// Wait until one of `sockets` has something to read (or was closed by
/// its peer), for at most `timeout_ms`. `ready` says which, in the same
/// order. Nothing is ready when the time ran out or a signal came.
pub(crate) fn wait_any_readable(
    sockets: &[i32],
    ready: &mut [bool],
    timeout_ms: i32,
) -> io::Result<()> {
    let mut asked: Vec<libc::pollfd> = sockets
        .iter()
        .map(|fd| libc::pollfd {
            fd: *fd,
            events: libc::POLLIN,
            revents: 0,
        })
        .collect();
    ready.fill(false);
    // SAFETY: `asked` is a valid, writable array of `asked.len()`
    // pollfd for the whole call; poll writes only their `revents`.
    let result = unsafe { libc::poll(asked.as_mut_ptr(), asked.len() as libc::nfds_t, timeout_ms) };
    if result < 0 {
        let error = io::Error::last_os_error();
        return if error.kind() == io::ErrorKind::Interrupted {
            Ok(())
        } else {
            Err(error)
        };
    }
    for (ready, asked) in ready.iter_mut().zip(&asked) {
        *ready = asked.revents != 0;
    }
    Ok(())
}

/// Set when the process was asked to end (see `watch_end`).
static END_ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

extern "C" fn end_asked_handler(_signal: libc::c_int) {
    // Storing in an atomic is all a handler of a signal may safely do,
    // and all this one does.
    END_ASKED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// From now on SIGTERM and SIGINT do not end the process: they are
/// remembered, for `end_asked` to tell. A system call that was waiting
/// returns (`Interrupted`), so that who waits looks.
pub(crate) fn watch_end() -> io::Result<()> {
    // SAFETY: an all-zero sigaction is a valid one (no flags, an empty
    // set of signals to hold back). No SA_RESTART: a wait is cut short.
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = end_asked_handler as usize;
    for signal in [libc::SIGTERM, libc::SIGINT] {
        // SAFETY: `action` is a valid sigaction that outlives the call;
        // its handler only stores in an atomic, which is safe in a
        // handler; the old action is not asked for.
        if unsafe { libc::sigaction(signal, &action, std::ptr::null_mut()) } != 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Whether SIGTERM or SIGINT came since `watch_end`.
pub(crate) fn end_asked() -> bool {
    END_ASKED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Bind the calling thread to one CPU.
pub(crate) fn pin_current_thread(cpu: usize) -> io::Result<()> {
    if cpu >= libc::CPU_SETSIZE as usize {
        return Err(io::Error::from_raw_os_error(libc::EINVAL));
    }
    // SAFETY: an all-zero cpu_set_t is a valid, empty set.
    let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    // SAFETY: `set` is a valid cpu_set_t and `cpu` is below CPU_SETSIZE,
    // checked above.
    unsafe { libc::CPU_SET(cpu, &mut set) };
    // SAFETY: pid 0 means the calling thread; `set` is valid for the
    // size passed.
    let result =
        unsafe { libc::sched_setaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &set) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Give the calling thread the real-time policy SCHED_FIFO at `priority`
/// (1 to 99).
pub(crate) fn set_fifo_priority(priority: u8) -> io::Result<()> {
    let param = libc::sched_param {
        sched_priority: libc::c_int::from(priority),
    };
    // SAFETY: pid 0 means the calling thread; `param` is a valid
    // sched_param that outlives the call.
    let result = unsafe { libc::sched_setscheduler(0, libc::SCHED_FIFO, &param) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Tell the allocator of the C library never to give memory back to the
/// kernel: not the top of the heap when enough of it is free, and not a
/// large block of its own, which it would otherwise map and unmap by
/// itself. `true` if the library took both settings.
///
/// Memory given back is taken out of the address space of the process,
/// and the kernel then interrupts every CPU the process runs on, the
/// live ones too, to have them forget those pages. Measured in step
/// P1.9a: three times an hour, from the thread that frees a graph after
/// a swap, in the middle of a compute phase.
pub(crate) fn keep_the_heap() -> bool {
    // SAFETY: mallopt takes two integers and changes two settings of the
    // allocator, under the allocator's own lock; it touches no memory of
    // ours.
    let never_trim = unsafe { libc::mallopt(libc::M_TRIM_THRESHOLD, libc::c_int::MAX) };
    // SAFETY: as above.
    let never_map = unsafe { libc::mallopt(libc::M_MMAP_MAX, 0) };
    never_trim == 1 && never_map == 1
}

/// Keep every page of the process in memory, now and in the future: a
/// page fault on a live thread is an entry into the kernel.
pub(crate) fn lock_memory() -> io::Result<()> {
    // SAFETY: mlockall takes flags only and touches no memory of ours.
    let result = unsafe { libc::mlockall(libc::MCL_CURRENT | libc::MCL_FUTURE) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// The CPU the calling thread is running on.
pub(crate) fn current_cpu() -> Option<usize> {
    // SAFETY: sched_getcpu takes no argument and only returns a number.
    let cpu = unsafe { libc::sched_getcpu() };
    usize::try_from(cpu).ok()
}

/// The kernel's number for the calling thread.
pub(crate) fn thread_id() -> i32 {
    // SAFETY: gettid takes no argument and cannot fail.
    unsafe { libc::gettid() }
}

/// Scheduling policy for `set_policy`.
pub(crate) enum RawPolicy {
    Fifo(u8),
    Other,
    Idle,
}

/// Give thread `tid` (0: the calling thread) a scheduling policy.
pub(crate) fn set_policy(tid: i32, policy: &RawPolicy) -> io::Result<()> {
    let (policy, priority) = match policy {
        RawPolicy::Fifo(priority) => (libc::SCHED_FIFO, libc::c_int::from(*priority)),
        RawPolicy::Other => (libc::SCHED_OTHER, 0),
        RawPolicy::Idle => (libc::SCHED_IDLE, 0),
    };
    let param = libc::sched_param {
        sched_priority: priority,
    };
    // SAFETY: `param` is a valid sched_param that outlives the call; the
    // kernel checks `tid` and the policy and reports an error for a
    // thread that does not exist.
    let result = unsafe { libc::sched_setscheduler(tid, policy, &param) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Bind thread `tid` (0: the calling thread) to the CPUs of `cpus`.
pub(crate) fn set_affinity(tid: i32, cpus: &[usize]) -> io::Result<()> {
    // SAFETY: an all-zero cpu_set_t is a valid, empty set.
    let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    for &cpu in cpus {
        if cpu >= libc::CPU_SETSIZE as usize {
            return Err(io::Error::from_raw_os_error(libc::EINVAL));
        }
        // SAFETY: `set` is a valid cpu_set_t and `cpu` is below
        // CPU_SETSIZE, checked above.
        unsafe { libc::CPU_SET(cpu, &mut set) };
    }
    // SAFETY: `set` is valid for the size passed; the kernel checks
    // `tid`.
    let result =
        unsafe { libc::sched_setaffinity(tid, std::mem::size_of::<libc::cpu_set_t>(), &set) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Sleep as long as `word` holds `expected`, until another thread calls
/// `futex_wake` on it. May return early: callers check the value again.
pub(crate) fn futex_wait(word: &AtomicU32, expected: u32) {
    // SAFETY: `word` is a valid, aligned 32-bit value that lives for the
    // whole call; FUTEX_WAIT only reads it. The timeout is null (wait
    // without limit) and the last two arguments are unused by this
    // operation.
    unsafe {
        libc::syscall(
            libc::SYS_futex,
            word.as_ptr(),
            libc::FUTEX_WAIT | libc::FUTEX_PRIVATE_FLAG,
            expected,
            std::ptr::null::<libc::timespec>(),
            std::ptr::null::<u32>(),
            0u32,
        );
    }
}

/// Wake every thread sleeping in `futex_wait` on `word`.
pub(crate) fn futex_wake_all(word: &AtomicU32) {
    // SAFETY: `word` is a valid, aligned 32-bit value; FUTEX_WAKE does
    // not access it, only uses its address as a key. The remaining
    // arguments are unused by this operation.
    unsafe {
        libc::syscall(
            libc::SYS_futex,
            word.as_ptr(),
            libc::FUTEX_WAKE | libc::FUTEX_PRIVATE_FLAG,
            i32::MAX,
            std::ptr::null::<libc::timespec>(),
            std::ptr::null::<u32>(),
            0u32,
        );
    }
}

/// Open a device of the kernel for reading, without ever blocking on
/// it. Returns the descriptor.
pub(crate) fn open_device(path: &std::ffi::CStr) -> io::Result<i32> {
    // SAFETY: `path` is a valid C string that outlives the call, and the
    // flags ask for nothing that needs a third argument.
    let fd = unsafe {
        libc::open(
            path.as_ptr(),
            libc::O_RDONLY | libc::O_NONBLOCK | libc::O_CLOEXEC,
        )
    };
    if fd >= 0 {
        Ok(fd)
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Close a descriptor this process opened.
pub(crate) fn close_descriptor(fd: i32) {
    // SAFETY: closing a descriptor has no memory to get wrong; the
    // caller owns `fd` and does not use it again.
    unsafe { libc::close(fd) };
}

/// A request to a device that takes a structure and only reads it.
/// `T` must be the plain structure the kernel defines for `request`.
pub(crate) fn device_request<T>(fd: i32, request: u32, argument: &T) -> io::Result<()> {
    // SAFETY: `argument` is a valid, initialised `T` that outlives the
    // call; the callers of this module pass the structure whose size is
    // written in `request`, and requests that write to it are not made
    // through this function.
    let result =
        unsafe { libc::ioctl(fd, libc::Ioctl::from(request), std::ptr::from_ref(argument)) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// A request to a device that takes nothing.
pub(crate) fn device_request_bare(fd: i32, request: u32) -> io::Result<()> {
    // SAFETY: the request has no argument for the kernel to read or
    // write.
    let result = unsafe { libc::ioctl(fd, libc::Ioctl::from(request)) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// What a wait on one descriptor ended with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Readable {
    /// There is something to read.
    Yes,
    /// The time ran out, or the sleep was cut short by a signal.
    NotYet,
    /// The descriptor is of no use any more.
    Broken,
}

/// Sleep until `fd` has something to read, for `timeout_ms` at the
/// most. A blocking system call: wait phase only.
pub(crate) fn wait_readable(fd: i32, timeout_ms: i32) -> Readable {
    let mut descriptor = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `descriptor` is one valid pollfd, and the count says one.
    let result = unsafe { libc::poll(&mut descriptor, 1, timeout_ms) };
    if result <= 0 {
        return Readable::NotYet;
    }
    if descriptor.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
        Readable::Broken
    } else if descriptor.revents & libc::POLLIN != 0 {
        Readable::Yes
    } else {
        Readable::NotYet
    }
}

/// Read into `buffer` whatever `fd` has, without blocking. The number
/// of bytes, or the error of the kernel.
pub(crate) fn read_some(fd: i32, buffer: &mut [u8]) -> io::Result<usize> {
    // SAFETY: `buffer` is valid for writes of its whole length, which is
    // the length given to the kernel.
    let result = unsafe { libc::read(fd, buffer.as_mut_ptr().cast(), buffer.len()) };
    usize::try_from(result).map_err(|_| io::Error::last_os_error())
}

/// What the kernel calls a handler of a signal that wants the details:
/// the signal, what is known about it, and the state of the thread at
/// the instant it was stopped.
pub(crate) type SignalHandler = extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void);

/// Have `handler` called when a thread of this process gets SIGSYS, the
/// signal the kernel sends in place of a system call it was told to
/// stop. For the whole process.
pub(crate) fn handle_stopped_calls(handler: SignalHandler) -> io::Result<()> {
    // SAFETY: an all-zero sigaction is a valid one (no handler, no
    // flags, an empty set of signals to hold back).
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_sigaction = handler as usize;
    action.sa_flags = libc::SA_SIGINFO;
    // SAFETY: `action` is a valid sigaction that outlives the call; the
    // old one is not asked for. `handler` is a function of this program
    // that lives as long as the process.
    let result = unsafe { libc::sigaction(libc::SIGSYS, &action, std::ptr::null_mut()) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// The handler of a signal as the kernel keeps it: not the structure of
/// the C library, which hides the last field that matters here.
#[repr(C)]
struct KernelAction {
    handler: usize,
    flags: u64,
    restorer: usize,
    mask: u64,
}

/// Where the code is that ends the handler of SIGSYS: a few bytes of
/// the C library that make the system call `rt_sigreturn`, and that the
/// library gives the kernel with every handler. Asked of the kernel
/// itself, after [`handle_stopped_calls`].
pub(crate) fn end_of_handler() -> io::Result<usize> {
    let mut action = KernelAction {
        handler: 0,
        flags: 0,
        restorer: 0,
        mask: 0,
    };
    // SAFETY: with no new action the kernel only writes the current one
    // into `action`, which has the layout of its own structure on
    // x86-64 and outlives the call; the last argument is the size of
    // its set of signals, eight bytes.
    let result = unsafe {
        libc::syscall(
            libc::SYS_rt_sigaction,
            libc::SIGSYS,
            std::ptr::null::<KernelAction>(),
            &mut action as *mut KernelAction,
            std::mem::size_of::<u64>(),
        )
    };
    // SA_RESTORER, which the C library sets on x86-64.
    const WITH_RESTORER: u64 = 0x0400_0000;
    if result != 0 {
        Err(io::Error::last_os_error())
    } else if action.flags & WITH_RESTORER == 0 || action.restorer == 0 {
        Err(io::Error::other(
            "the C library gave the kernel no code to end a signal handler with",
        ))
    } else {
        Ok(action.restorer)
    }
}

/// Ask the kernel to look at `selector` before every system call of the
/// calling thread, and to send SIGSYS in place of the call when it
/// holds 1; calls made from the `length` bytes of code at `allowed` are
/// let through whatever it holds (Syscall User Dispatch).
///
/// `selector` must live as long as the thread: the kernel keeps its
/// address.
pub(crate) fn stop_calls_by(
    selector: &'static std::thread::LocalKey<crate::dispatch::State>,
    allowed: usize,
    length: usize,
) -> io::Result<()> {
    /// From `linux/prctl.h`: the C library crate does not have them for
    /// this target.
    const PR_SET_SYSCALL_USER_DISPATCH: libc::c_int = 59;
    const PR_SYS_DISPATCH_ON: libc::c_ulong = 1;
    let address = selector.with(|state| state.selector.as_ptr());
    // SAFETY: `address` is the byte of an atomic in the thread-local
    // storage of the calling thread, which lives until the thread ends,
    // and with the thread ends the setting made here; the kernel only
    // reads it. The other arguments are plain numbers.
    let result = unsafe {
        libc::prctl(
            PR_SET_SYSCALL_USER_DISPATCH,
            PR_SYS_DISPATCH_ON,
            allowed as libc::c_ulong,
            length as libc::c_ulong,
            address,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// A system call the kernel stopped: its number, where the program was
/// (the instruction after the call) and its six arguments.
#[derive(Clone, Copy, Debug)]
pub(crate) struct StoppedCall {
    pub number: u64,
    pub address: u64,
    pub arguments: [u64; 6],
}

/// The system call a handler of SIGSYS was called for, from the state
/// of the thread the kernel hands it. On x86-64 the number is in RAX
/// (the kernel puts it back there before the signal) and the arguments
/// in RDI, RSI, RDX, R10, R8 and R9.
pub(crate) fn stopped_call(context: *mut libc::c_void) -> StoppedCall {
    // SAFETY: the kernel calls a handler set with SA_SIGINFO with a
    // pointer to a valid ucontext_t on the stack of the thread, which
    // stays there until the handler returns; it is only read here.
    let registers = unsafe { (*context.cast::<libc::ucontext_t>()).uc_mcontext.gregs };
    let register = |which: libc::c_int| registers[which as usize] as u64;
    StoppedCall {
        number: register(libc::REG_RAX),
        address: register(libc::REG_RIP),
        arguments: [
            register(libc::REG_RDI),
            register(libc::REG_RSI),
            register(libc::REG_RDX),
            register(libc::REG_R10),
            register(libc::REG_R8),
            register(libc::REG_R9),
        ],
    }
}

/// Make a system call by its number, and return what the kernel
/// returns: the result, or the error as a negative number.
pub(crate) fn call_kernel(number: u64, arguments: &[u64; 6]) -> i64 {
    // SAFETY: this repeats, with the same number and the same six
    // values, a system call the program itself had made and the kernel
    // had stopped: whatever those values point to is the business of
    // the code that made the call, as it would have been.
    let result = unsafe {
        libc::syscall(
            number as libc::c_long,
            arguments[0],
            arguments[1],
            arguments[2],
            arguments[3],
            arguments[4],
            arguments[5],
        )
    };
    if result == -1 {
        // The C library turns an error into -1 and a number apart.
        -i64::from(
            io::Error::last_os_error()
                .raw_os_error()
                .unwrap_or(libc::ENOSYS),
        )
    } else {
        result
    }
}

/// Give the program `result` as what its stopped system call returned:
/// it finds it in RAX when the handler ends.
pub(crate) fn answer_stopped_call(context: *mut libc::c_void, result: i64) {
    // SAFETY: as in `stopped_call`, `context` is the valid ucontext_t
    // the kernel gave the handler; the kernel puts its registers back
    // into the thread when the handler returns, and RAX is where a
    // system call leaves its result.
    unsafe {
        (*context.cast::<libc::ucontext_t>()).uc_mcontext.gregs[libc::REG_RAX as usize] = result;
    }
}

/// Whether the processor has AVX2 and FMA. The standard library asks the
/// processor once (an instruction, not a system call) and remembers.
pub(crate) fn has_avx2_and_fma() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// Run a filter cascade over a block: with the vector instructions
/// where the processor has them, a value at a time elsewhere.
#[inline]
pub(crate) fn cascade(stages: &mut [crate::dsp::Stage], block: crate::dsp::Block<'_>) {
    #[cfg(target_arch = "x86_64")]
    if has_avx2_and_fma() {
        // SAFETY: `run_vector` is an ordinary safe function but for the
        // instructions it is compiled to, AVX2 and FMA, and the
        // processor was just asked for both.
        unsafe { crate::dsp::run_vector(stages, block) };
        return;
    }
    crate::dsp::run_plain(stages, block);
}

/// Bits of the control register of the vector unit (MXCSR): a result
/// too small for the normal form becomes zero (FTZ), and an operand in
/// that form counts as zero (DAZ).
#[cfg(target_arch = "x86_64")]
const FLUSH_TO_ZERO: u32 = 1 << 15;
#[cfg(target_arch = "x86_64")]
const DENORMALS_ARE_ZERO: u32 = 1 << 6;

/// Have the calling thread treat the numbers too small for the normal
/// form (denormals) as zero, or not; returns whether it did before. A
/// setting of the thread: every thread has its own, copied when it is
/// made from the thread that makes it.
pub(crate) fn flush_denormals(on: bool) -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        let mut control: u32 = 0;
        // SAFETY: `stmxcsr` writes the four bytes of the register at
        // the address it is given, a local variable of that size, and
        // `ldmxcsr` reads them back from there. Only the two bits named
        // above are changed: the rounding mode and the masks of the
        // exceptions stay as the thread had them. The code compiled
        // from Rust assumes the default floating-point environment;
        // with these two bits set it sees a zero where it would have
        // seen a number below 1.2e-38, and nothing else changes.
        unsafe {
            core::arch::asm!(
                "stmxcsr dword ptr [{address}]",
                address = in(reg) &raw mut control,
                options(nostack),
            );
        }
        let before = control & (FLUSH_TO_ZERO | DENORMALS_ARE_ZERO) != 0;
        if on {
            control |= FLUSH_TO_ZERO | DENORMALS_ARE_ZERO;
        } else {
            control &= !(FLUSH_TO_ZERO | DENORMALS_ARE_ZERO);
        }
        // SAFETY: as above; the register is read from a local variable.
        unsafe {
            core::arch::asm!(
                "ldmxcsr dword ptr [{address}]",
                address = in(reg) &raw const control,
                options(nostack, readonly),
            );
        }
        before
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = on;
        false
    }
}
