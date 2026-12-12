#include "plugin_binary.hpp"

#include <array>
#include <cstdint>
#include <cstring>
#include <fstream>
#include <limits>
#include <optional>
#include <vector>

#ifdef _WIN32
#  define WIN32_LEAN_AND_MEAN
#  define NOMINMAX
#  include <windows.h>
#elif defined(__linux__)
#  include <elf.h>
#endif

namespace vise::offline::detail {
namespace {

constexpr char entry_name[] = "vise_plugin_init";
constexpr char shvi_entry_name[] = "shvi_plugin_load";

class BinaryFile {
public:
    explicit BinaryFile(const std::filesystem::path& path)
#ifndef _WIN32
        : file_(path, std::ios::binary)
#endif
    {
#ifdef _WIN32
        file_ = CreateFileW(path.c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr,
                            OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
        LARGE_INTEGER size{};
        if (file_ == INVALID_HANDLE_VALUE || !GetFileSizeEx(file_, &size))
            return;
        size_ = static_cast<uint64_t>(size.QuadPart);
#else
        if (!file_)
            return;
        file_.seekg(0, std::ios::end);
        const auto size = file_.tellg();
        if (size < 0)
            return;
        size_ = static_cast<uint64_t>(size);
#endif
        open_ = true;
    }

    ~BinaryFile()
    {
#ifdef _WIN32
        if (file_ != INVALID_HANDLE_VALUE)
            CloseHandle(file_);
#endif
    }

    BinaryFile(const BinaryFile&) = delete;
    BinaryFile& operator=(const BinaryFile&) = delete;

    bool open() const noexcept { return open_; }
    uint64_t size() const noexcept { return size_; }

    template<typename T>
    bool read(uint64_t offset, T& value)
    {
        if (offset > size_ || sizeof(T) > size_ - offset)
            return false;
#ifdef _WIN32
        LARGE_INTEGER location{};
        location.QuadPart = static_cast<LONGLONG>(offset);
        constexpr auto bytes = static_cast<DWORD>(sizeof(T));
        DWORD read_count = 0;
        return SetFilePointerEx(file_, location, nullptr, FILE_BEGIN) &&
               ReadFile(file_, &value, bytes, &read_count, nullptr) && read_count == bytes;
#else
        file_.clear();
        file_.seekg(static_cast<std::streamoff>(offset));
        return static_cast<bool>(file_.read(reinterpret_cast<char*>(&value), sizeof(T)));
#endif
    }

private:
#ifdef _WIN32
    HANDLE file_ = INVALID_HANDLE_VALUE;
#else
    std::ifstream file_;
#endif
    uint64_t size_ = 0;
    bool open_ = false;
};

#ifdef _WIN32
PluginBinary inspect(BinaryFile& file)
{
    IMAGE_DOS_HEADER dos{};
    IMAGE_NT_HEADERS64 pe{};
    if (!file.read(0, dos) || dos.e_magic != IMAGE_DOS_SIGNATURE || dos.e_lfanew <= 0 ||
        !file.read(static_cast<uint64_t>(dos.e_lfanew), pe) || pe.Signature != IMAGE_NT_SIGNATURE ||
        pe.OptionalHeader.Magic != IMAGE_NT_OPTIONAL_HDR64_MAGIC ||
        pe.FileHeader.SizeOfOptionalHeader < sizeof(pe.OptionalHeader)) {
        return PluginBinary::invalid;
    }

    if (pe.OptionalHeader.NumberOfRvaAndSizes <= IMAGE_DIRECTORY_ENTRY_EXPORT)
        return PluginBinary::plain;
    const auto exports = pe.OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXPORT];
    if (exports.VirtualAddress == 0)
        return PluginBinary::plain;

    std::vector<IMAGE_SECTION_HEADER> sections(pe.FileHeader.NumberOfSections);
    auto offset = static_cast<uint64_t>(dos.e_lfanew) + offsetof(IMAGE_NT_HEADERS64, OptionalHeader) +
                  pe.FileHeader.SizeOfOptionalHeader;
    for (auto& section : sections) {
        if (!file.read(offset, section))
            return PluginBinary::invalid;
        offset += sizeof(section);
    }
    const auto read_rva = [&](uint64_t rva, auto& value) {
        if (rva < pe.OptionalHeader.SizeOfHeaders) {
            return sizeof(value) <= pe.OptionalHeader.SizeOfHeaders - rva &&
                   file.read(rva, value);
        }
        for (const auto& section : sections) {
            if (rva < section.VirtualAddress)
                continue;
            const auto delta = rva - section.VirtualAddress;
            if (delta < section.SizeOfRawData && sizeof(value) <= section.SizeOfRawData - delta)
                return file.read(section.PointerToRawData + delta, value);
        }
        return false;
    };

    IMAGE_EXPORT_DIRECTORY table{};
    if (exports.Size < sizeof(table) || !read_rva(exports.VirtualAddress, table))
        return PluginBinary::invalid;
    const auto find_export = [&](const char* target, std::size_t target_buf_len) -> int {
        uint64_t first = 0;
        uint64_t end = table.NumberOfNames;
        while (first < end) {
            const auto mid = first + (end - first) / 2;
            DWORD name_rva = 0;
            char name[32]{};
            const std::size_t read_len =
                target_buf_len < sizeof(name) ? target_buf_len : sizeof(name);
            if (!read_rva(table.AddressOfNames + mid * sizeof(name_rva), name_rva))
                return -1;
            std::memset(name, 0, sizeof(name));
            for (std::size_t i = 0; i < read_len; ++i) {
                char ch = '\0';
                if (!read_rva(name_rva + i, ch))
                    return -1;
                name[i] = ch;
                if (ch == '\0')
                    break;
            }
            const int order = std::strncmp(name, target, read_len);
            if (order == 0)
                return 1;
            if (order < 0)
                first = mid + 1;
            else
                end = mid;
        }
        return 0;
    };

    const int has_vise = find_export(entry_name, sizeof(entry_name));
    if (has_vise < 0)
        return PluginBinary::invalid;
    if (has_vise > 0)
        return PluginBinary::sdk;

    const int has_shvi = find_export(shvi_entry_name, sizeof(shvi_entry_name));
    if (has_shvi < 0)
        return PluginBinary::invalid;
    if (has_shvi > 0)
        return PluginBinary::shvi;
    return PluginBinary::plain;
}

#elif defined(__linux__)
PluginBinary inspect(BinaryFile& file)
{
    Elf64_Ehdr elf{};
    if (!file.read(0, elf) || std::memcmp(elf.e_ident, ELFMAG, SELFMAG) != 0 ||
        elf.e_ident[EI_CLASS] != ELFCLASS64 || elf.e_ident[EI_DATA] != ELFDATA2LSB ||
        elf.e_machine == EM_NONE ||
#if defined(__x86_64__)
        elf.e_machine != EM_X86_64 ||
#elif defined(__aarch64__)
        elf.e_machine != EM_AARCH64 ||
#endif
        elf.e_type != ET_DYN || elf.e_phentsize != sizeof(Elf64_Phdr) ||
        elf.e_phoff > file.size() || elf.e_phnum > (file.size() - elf.e_phoff) / sizeof(Elf64_Phdr)) {
        return PluginBinary::invalid;
    }

    // Use the loader's dynamic tables so stripped files without section headers work.
    std::vector<Elf64_Phdr> segments(elf.e_phnum);
    Elf64_Phdr dynamic{};
    bool has_dynamic = false;
    for (std::size_t i = 0; i < segments.size(); ++i) {
        if (!file.read(elf.e_phoff + i * sizeof(Elf64_Phdr), segments[i]))
            return PluginBinary::invalid;
        if (segments[i].p_type == PT_DYNAMIC) {
            dynamic = segments[i];
            has_dynamic = true;
        }
    }
    const auto to_offset = [&](uint64_t addr) -> std::optional<uint64_t> {
        for (const auto& segment : segments) {
            if (segment.p_type != PT_LOAD || addr < segment.p_vaddr || segment.p_offset > file.size())
                continue;
            const auto delta = addr - segment.p_vaddr;
            if (delta < segment.p_filesz && delta < file.size() - segment.p_offset)
                return segment.p_offset + delta;
        }
        return std::nullopt;
    };

    if (!has_dynamic || dynamic.p_offset > file.size() ||
        dynamic.p_filesz > file.size() - dynamic.p_offset) {
        return PluginBinary::invalid;
    }
    uint64_t symtab = 0, strtab = 0, strsize = 0, syment = 0, sysv_hash = 0, gnu_hash = 0;
    bool has_syment = false;
    for (uint64_t pos = 0; pos < dynamic.p_filesz / sizeof(Elf64_Dyn); ++pos) {
        Elf64_Dyn entry{};
        if (!file.read(dynamic.p_offset + pos * sizeof(entry), entry))
            return PluginBinary::invalid;
        if (entry.d_tag == DT_NULL)
            break;
        switch (entry.d_tag) {
        case DT_SYMTAB: symtab = entry.d_un.d_ptr; break;
        case DT_STRTAB: strtab = entry.d_un.d_ptr; break;
        case DT_STRSZ: strsize = entry.d_un.d_val; break;
        case DT_SYMENT: syment = entry.d_un.d_val; has_syment = true; break;
        case DT_HASH: sysv_hash = entry.d_un.d_ptr; break;
        case DT_GNU_HASH: gnu_hash = entry.d_un.d_ptr; break;
        default: break;
        }
    }
    const auto symbols = to_offset(symtab);
    const auto strings = to_offset(strtab);
    if (symtab == 0 || strtab == 0 || !symbols || !strings ||
        strsize > file.size() - *strings ||
        (has_syment && syment != sizeof(Elf64_Sym))) {
        return PluginBinary::invalid;
    }
    const uint64_t max_symbols = (file.size() - *symbols) / sizeof(Elf64_Sym);

    const auto matches_name = [&](uint32_t index, const char* target, std::size_t target_size) {
        Elf64_Sym symbol{};
        char name[32]{};
        if (target_size > sizeof(name) || uint64_t{index} >= max_symbols ||
            !file.read(*symbols + uint64_t{index} * sizeof(symbol), symbol) ||
            symbol.st_shndx == SHN_UNDEF || symbol.st_name >= strsize ||
            target_size > strsize - symbol.st_name) {
            return false;
        }
        const auto binding = ELF64_ST_BIND(symbol.st_info);
        const auto visibility = ELF64_ST_VISIBILITY(symbol.st_other);
        if ((binding != STB_GLOBAL && binding != STB_WEAK) ||
            (visibility != STV_DEFAULT && visibility != STV_PROTECTED)) {
            return false;
        }
        for (std::size_t i = 0; i < target_size; ++i) {
            if (!file.read(*strings + symbol.st_name + i, name[i]))
                return false;
        }
        return std::memcmp(name, target, target_size) == 0;
    };

    if (gnu_hash != 0) {
        const auto base = to_offset(gnu_hash);
        std::array<uint32_t, 4> header{};
        if (!base || !file.read(*base, header) || header[0] == 0 || header[2] == 0)
            return PluginBinary::invalid;
        const auto [bucket_count, first_symbol, bloom_count, bloom_shift] = header;
        static_cast<void>(bloom_shift);
        const uint64_t remaining_after_header = file.size() - *base - sizeof(header);
        const uint64_t bloom_bytes = uint64_t{bloom_count} * sizeof(Elf64_Addr);
        const uint64_t bucket_bytes = uint64_t{bucket_count} * sizeof(uint32_t);
        if (bloom_bytes > remaining_after_header ||
            bucket_bytes > remaining_after_header - bloom_bytes) {
            return PluginBinary::invalid;
        }
        const auto buckets = *base + sizeof(header) + bloom_bytes;
        const auto chains = buckets + bucket_bytes;
        const auto lookup_gnu = [&](const char* target, std::size_t target_size) -> int {
            uint32_t hash = 5381;
            for (std::size_t i = 0; i + 1 < target_size; ++i)
                hash = hash * 33u + static_cast<unsigned char>(target[i]);
            uint32_t index = 0;
            if (!file.read(buckets + uint64_t{hash % bucket_count} * sizeof(index), index))
                return -1;
            if (index == 0)
                return 0;
            if (index < first_symbol || uint64_t{index} >= max_symbols)
                return -1;
            for (; uint64_t{index} < max_symbols; ++index) {
                uint32_t value = 0;
                if (!file.read(chains + uint64_t{index - first_symbol} * sizeof(value), value))
                    return -1;
                if ((value | 1u) == (hash | 1u) && matches_name(index, target, target_size))
                    return 1;
                if ((value & 1u) != 0)
                    return 0;
                if (index == std::numeric_limits<uint32_t>::max())
                    break;
            }
            return -1;
        };
        const int has_vise = lookup_gnu(entry_name, sizeof(entry_name));
        if (has_vise < 0)
            return PluginBinary::invalid;
        if (has_vise > 0)
            return PluginBinary::sdk;
        const int has_shvi = lookup_gnu(shvi_entry_name, sizeof(shvi_entry_name));
        if (has_shvi < 0)
            return PluginBinary::invalid;
        if (has_shvi > 0)
            return PluginBinary::shvi;
        return PluginBinary::plain;
    }

    const auto base = to_offset(sysv_hash);
    std::array<uint32_t, 2> header{};
    if (sysv_hash == 0 || !base || !file.read(*base, header) ||
        header[0] == 0 || header[1] == 0 ||
        header[1] > max_symbols ||
        (uint64_t{header[0]} + uint64_t{header[1]}) * sizeof(uint32_t) >
            file.size() - *base - sizeof(header)) {
        return PluginBinary::invalid;
    }
    bool found_shvi = false;
    for (uint32_t i = 1; i < header[1]; ++i) {
        if (matches_name(i, entry_name, sizeof(entry_name)))
            return PluginBinary::sdk;
        if (!found_shvi && matches_name(i, shvi_entry_name, sizeof(shvi_entry_name)))
            found_shvi = true;
    }
    return found_shvi ? PluginBinary::shvi : PluginBinary::plain;
}
#else
PluginBinary inspect(BinaryFile&)
{
    return PluginBinary::invalid;
}
#endif

} // namespace

PluginBinary inspect_plugin_binary(const std::filesystem::path& path)
{
    BinaryFile file(path);
    return file.open() ? inspect(file) : PluginBinary::unreadable;
}

} // namespace vise::offline::detail
