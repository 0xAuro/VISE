#pragma once

#include <cstddef>

#ifdef _WIN32

#include <stop_token>

#ifndef WIN32_LEAN_AND_MEAN
#  define WIN32_LEAN_AND_MEAN
#endif
#ifndef NOMINMAX
#  define NOMINMAX
#endif

#include <windows.h>

namespace vise::core {

// Live overlays must let the runner select its D3D12 runtime before probing.
// Wine uses vkd3d and does not load the native D3D12Core.dll.
//
// `boot_settled`, when not null, must also be true. vise_core passes a callback
// that stays false until the game image is attached, the runtime is active,
// and the first script tick plus overlay_init_delay_ms have elapsed. A null
// callback keeps the graphics-only wait (unit tests, and hosts with no gate).
// The dummy D3D12CreateDevice inside probe_dx12_vtables must not run before
// that: on VODKA it deadlocks nvwgf2umx while boot pipelines compile.
bool dx12_overlay_ready() noexcept;
bool wait_for_dx12_overlay_ready(std::stop_token stop,
                                 bool (*install_pending)() noexcept = nullptr,
                                 bool (*boot_settled)() noexcept = nullptr);

// Runtime COM vtable entry points discovered via a temporary DX12 swap chain
// and command queue.
struct Dx12VtableDiscovery {
    static constexpr std::size_t swapchain_present_slot = 8u;
    static constexpr std::size_t swapchain_resize_buffers_slot = 13u;
    static constexpr std::size_t command_queue_execute_lists_slot = 10u;

    HRESULT hr = E_FAIL;
    void* swapchain_present = nullptr;
    void* swapchain_resize_buffers = nullptr;
    void* command_queue_execute_lists = nullptr;
    bool used_warp = false;
};

enum class Dx12ProbeMatch { invalid, shared, wrapped };

Dx12ProbeMatch compare_dx12_probes(const Dx12VtableDiscovery& first,
                                   const Dx12VtableDiscovery& second) noexcept;

// Probes runtime COM vtable pointers for IDXGISwapChain::Present (slot 8),
// IDXGISwapChain::ResizeBuffers (slot 13), and
// ID3D12CommandQueue::ExecuteCommandLists (slot 10) using a temporary hidden
// Win32 window and temporary DX12/DXGI objects. All temporary resources are
// released before returning.
Dx12VtableDiscovery probe_dx12_vtables(bool prefer_warp = false) noexcept;

} // namespace vise::core

#endif // _WIN32
