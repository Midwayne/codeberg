function(cberg_add_bench name)
  add_executable(${name} ${name}.c)
  target_link_libraries(${name} PRIVATE codeberg::codeberg)
  target_include_directories(${name} PRIVATE
    ${CMAKE_CURRENT_SOURCE_DIR}
    ${CMAKE_CURRENT_SOURCE_DIR}/../src/common
    ${CMAKE_CURRENT_SOURCE_DIR}/../src/chunk)
endfunction()

cberg_add_bench(bench_strmap)
cberg_add_bench(bench_u64map)
cberg_add_bench(bench_chunk_table)
cberg_add_bench(bench_fingerprint)
cberg_add_bench(bench_graph)
cberg_add_bench(bench_embed)
cberg_add_bench(bench_index_save)
cberg_add_bench(bench_imports)
cberg_add_bench(bench_extract)
cberg_add_bench(bench_resolve)
cberg_add_bench(bench_graph_io)
